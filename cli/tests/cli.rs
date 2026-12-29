//! Runs the compiled binary.

const DEFAULT_OUTPUT: &str = "output.svg";
const PREVIOUS_CONTENT: &str = "previous content";

/// A metafile without any drawing.
const WMF: [u8; 24] = [
    1, 0, 9, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, // META_HEADER
    3, 0, 0, 0, 0, 0, // META_EOF
];

/// Creates an empty directory for the test called `name`, with an input file
/// that can be converted and one that cannot.
fn create_directory(name: &str) -> std::path::PathBuf {
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join("valid.wmf"), WMF).unwrap();
    std::fs::write(path.join("broken.wmf"), &WMF[..20]).unwrap();
    path
}

/// Returns a metafile whose document is larger than what a pipe buffers.
#[cfg(unix)]
fn large_wmf() -> Vec<u8> {
    let rectangle = [7, 0, 0, 0, 0x1B, 0x04, 9, 0, 9, 0, 0, 0, 0, 0];
    let (header, end) = WMF.split_at(18);

    [header, &rectangle.repeat(10_000), end].concat()
}

/// Runs wmf-cli in `directory` and returns whether it succeeded.
fn run(directory: &std::path::Path, args: &[&str]) -> bool {
    wmf_cli(directory, args).output().unwrap().status.success()
}

/// Returns what was logged.
fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Prepares a run in `directory` that does not inherit the log filter of the
/// environment.
fn wmf_cli(
    directory: &std::path::Path,
    args: &[&str],
) -> std::process::Command {
    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_wmf-cli"));
    command.args(args).current_dir(directory).env_remove("RUST_LOG");
    command
}

/// Nothing can be lost in a device, so it can be both.
#[cfg(unix)]
#[test]
fn device_can_be_input_and_output() {
    let directory = create_directory("same_device");

    let output = wmf_cli(&directory, &["-i", "/dev/null", "-o", "/dev/null"])
        .output()
        .unwrap();

    // The input is empty, so the conversion itself fails.
    let log = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{log}");
    assert!(!log.contains("must be different files"), "{log}");
}

#[test]
fn errors_are_logged_whatever_the_environment_filters() {
    let directory = create_directory("error_filter");

    for filter in ["", "other=info", "other=off"] {
        for flags in [&[][..], &["--quiet"], &["--verbose"]] {
            let args = [&["-i", "missing.wmf"], flags].concat();
            let output = wmf_cli(&directory, &args)
                .env("RUST_LOG", filter)
                .output()
                .unwrap();

            let log = stderr(&output);
            assert_eq!(output.status.code(), Some(1), "{filter} {flags:?}");
            assert!(log.contains(" ERROR "), "{filter} {flags:?}: {log}");
        }
    }
}

/// With `--quiet`, the error is all there is to tell what went wrong.
#[test]
fn errors_name_the_file_that_failed() {
    let directory = create_directory("error_names_file");
    std::fs::create_dir(directory.join("directory")).unwrap();

    for (input, path, expected) in [
        ("missing.wmf", "given.svg", "failed to read missing.wmf"),
        ("valid.wmf", "missing/a.svg", "failed to create missing/a.svg"),
        ("valid.wmf", "directory", "failed to create directory"),
    ] {
        let output = wmf_cli(&directory, &["-i", input, "-o", path, "--quiet"])
            .output()
            .unwrap();

        let log = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{expected}: {log}");
        assert!(log.contains(expected), "{expected}: {log}");
    }
}

/// The path says nothing about the file behind it, only the opened input
/// does.
#[cfg(unix)]
#[test]
fn file_behind_stdin_is_not_overwritten() {
    let directory = create_directory("same_file_stdin");
    let input = directory.join("valid.wmf");

    let output = wmf_cli(&directory, &["-i", "/dev/stdin", "-o", "valid.wmf"])
        .stdin(std::fs::File::open(&input).unwrap())
        .output()
        .unwrap();

    let log = stderr(&output);
    assert_eq!(output.status.code(), Some(1), "{log}");
    assert!(log.contains("must be different files"), "{log}");
    assert_eq!(std::fs::read(&input).unwrap(), WMF);
}

/// An SVG that goes to stdout is only intact if nothing else is written
/// there. `/dev/stdout` is not opened here, because sandboxes may forbid it.
#[test]
fn flags_select_what_is_logged_to_stderr() {
    let directory = create_directory("log_level");

    for (flags, info, debug) in [
        (&[][..], true, false),
        (&["--quiet"], false, false),
        (&["--verbose"], true, true),
    ] {
        let args = [&["-i", "valid.wmf", "-o", "given.svg"], flags].concat();
        let output = wmf_cli(&directory, &args).output().unwrap();

        let log = stderr(&output);
        assert!(output.status.success(), "{flags:?}: {log}");
        assert!(output.stdout.is_empty(), "{flags:?}");
        assert_eq!(log.contains(" INFO "), info, "{flags:?}: {log}");
        assert_eq!(log.contains(" DEBUG "), debug, "{flags:?}: {log}");
    }
}

/// Whoever prepares a directory can also link the default name to a file of
/// the same file system without a symbolic link.
#[test]
fn hard_link_is_written_through_only_if_named() {
    struct TestCase {
        desc: &'static str,
        args: &'static [&'static str],
        link: &'static str,
        written_through: bool,
    }

    let cases = [
        TestCase {
            desc: "Default output",
            args: &["-i", "valid.wmf"],
            link: DEFAULT_OUTPUT,
            written_through: false,
        },
        TestCase {
            desc: "Given output",
            args: &["-i", "valid.wmf", "-o", "link.svg"],
            link: "link.svg",
            written_through: true,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let directory = create_directory(&format!("hard_link_{i}"));
        let target = directory.join("target");
        let link = directory.join(case.link);
        std::fs::write(&target, PREVIOUS_CONTENT).unwrap();
        std::fs::hard_link(&target, &link).unwrap();

        assert!(run(&directory, case.args), "case {i}: {}", case.desc);
        assert!(
            std::fs::read_to_string(&link).unwrap().starts_with("<svg "),
            "case {i}: {}: output",
            case.desc,
        );
        assert_eq!(
            std::fs::read_to_string(&target).unwrap() != PREVIOUS_CONTENT,
            case.written_through,
            "case {i}: {}: target was overwritten",
            case.desc,
        );
    }
}

#[test]
fn input_is_not_overwritten() {
    let directory = create_directory("same_file");
    std::fs::create_dir(directory.join("sub")).unwrap();
    let input = directory.join("valid.wmf");

    #[cfg(unix)]
    {
        std::fs::hard_link(&input, directory.join("hard.svg")).unwrap();
        std::os::unix::fs::symlink("valid.wmf", directory.join("link.svg"))
            .unwrap();
    }

    let mut outputs = vec![
        "valid.wmf",
        "./valid.wmf",
        "sub/../valid.wmf",
        input.to_str().unwrap(),
    ];
    if cfg!(unix) {
        outputs.extend(["hard.svg", "link.svg"]);
    }

    for path in outputs {
        let output = wmf_cli(&directory, &["-i", "valid.wmf", "-o", path])
            .output()
            .unwrap();

        let log = stderr(&output);
        assert_eq!(output.status.code(), Some(1), "{path}: {log}");
        assert!(log.contains("must be different files"), "{path}: {log}");
        assert_eq!(std::fs::read(&input).unwrap(), WMF, "{path}");
    }

    // The default output is replaced instead of being written to, which
    // loses the input just the same.
    let input = directory.join(DEFAULT_OUTPUT);
    std::fs::write(&input, WMF).unwrap();
    assert!(!run(&directory, &["-i", DEFAULT_OUTPUT]));
    assert_eq!(std::fs::read(&input).unwrap(), WMF);
}

/// As in `wmf-cli --verbose ... 2>&1 | head -1`.
#[test]
fn log_without_a_reader_does_not_stop_the_conversion() {
    let directory = create_directory("log_without_reader");

    for (flags, path) in [
        (&[][..], "default.svg"),
        (&["--quiet"], "quiet.svg"),
        (&["--verbose"], "verbose.svg"),
    ] {
        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);

        let args = [&["-i", "valid.wmf", "-o", path], flags].concat();
        let status =
            wmf_cli(&directory, &args).stderr(writer).status().unwrap();

        assert!(status.success(), "{flags:?}: {status}");
        assert!(directory.join(path).exists(), "{flags:?}");
    }
}

/// Only a document that was started is worth removing, not a file that could
/// not be opened.
#[test]
fn output_that_cannot_be_opened_is_kept() {
    let directory = create_directory("cannot_be_opened");
    let output = directory.join("given.svg");
    std::fs::write(&output, PREVIOUS_CONTENT).unwrap();
    let mut permissions = std::fs::metadata(&output).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&output, permissions).unwrap();

    // Permissions do not stop root.
    if std::fs::OpenOptions::new().write(true).open(&output).is_ok() {
        return;
    }

    assert!(!run(&directory, &["-i", "valid.wmf", "-o", "given.svg"]));
    assert_eq!(std::fs::read_to_string(&output).unwrap(), PREVIOUS_CONTENT);
}

/// A pipe or a device like `/dev/stdout` holds no document to remove.
#[cfg(unix)]
#[test]
fn pipe_is_kept_if_its_reader_stops() {
    let directory = create_directory("pipe");
    let pipe = directory.join("pipe");
    let made =
        std::process::Command::new("mkfifo").arg(&pipe).status().unwrap();
    assert!(made.success());

    // A smaller document could be written before the reader stops.
    std::fs::write(directory.join("large.wmf"), large_wmf()).unwrap();
    // If the conversion failed, the reader would wait forever for a writer.
    assert!(run(&directory, &["-i", "large.wmf"]));

    let reader = std::thread::spawn({
        let pipe = pipe.clone();
        move || {
            let mut file = std::fs::File::open(pipe).unwrap();
            std::io::Read::read_exact(&mut file, &mut [0; 1]).unwrap();
        }
    });

    assert!(!run(&directory, &["-i", "large.wmf", "-o", "pipe"]));
    reader.join().unwrap();
    assert!(pipe.exists());
}

/// A link like `/dev/stdout` is not the document, even if it leads to one.
#[cfg(unix)]
#[test]
fn partial_output_is_removed_unless_it_is_a_link() {
    for is_link in [false, true] {
        let directory = create_directory(&format!("partial_{is_link}"));
        let output = directory.join("given.svg");
        std::fs::write(directory.join("large.wmf"), large_wmf()).unwrap();
        if is_link {
            std::os::unix::fs::symlink("target", &output).unwrap();
        }

        // Ignoring the signal makes the write fail at the limit instead.
        let status = std::process::Command::new("sh")
            .args(["-c", "trap '' XFSZ; ulimit -f 8; exec \"$0\" \"$@\""])
            .arg(env!("CARGO_BIN_EXE_wmf-cli"))
            .args(["-i", "large.wmf", "-o", "given.svg"])
            .current_dir(&directory)
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap();

        assert_eq!(status.code(), Some(1), "output is a link: {is_link}");
        assert_eq!(output.is_symlink(), is_link);
        assert_eq!(output.exists(), is_link);
    }
}

/// Nothing but the output is left behind, whether it can be written or not.
#[test]
fn no_temporary_file_is_left() {
    for is_writable in [true, false] {
        let directory = create_directory(&format!("temporary_{is_writable}"));
        if !is_writable {
            // No file can take the place of a directory.
            std::fs::create_dir(directory.join(DEFAULT_OUTPUT)).unwrap();
        }

        assert_eq!(run(&directory, &["-i", "valid.wmf"]), is_writable);

        let names: std::collections::BTreeSet<_> =
            std::fs::read_dir(&directory)
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
        assert_eq!(
            names.iter().map(String::as_str).collect::<Vec<_>>(),
            ["broken.wmf", DEFAULT_OUTPUT, "valid.wmf"],
            "output is writable: {is_writable}",
        );
    }
}

#[test]
fn output_is_written_on_success_only() {
    struct TestCase {
        desc: &'static str,
        args: &'static [&'static str],
        output: &'static str,
        succeeds: bool,
    }

    let cases = [
        TestCase {
            desc: "Default output",
            args: &["-i", "valid.wmf"],
            output: DEFAULT_OUTPUT,
            succeeds: true,
        },
        TestCase {
            desc: "Given output",
            args: &["-i", "valid.wmf", "-o", "given.svg"],
            output: "given.svg",
            succeeds: true,
        },
        TestCase {
            desc: "Broken input",
            args: &["-i", "broken.wmf"],
            output: DEFAULT_OUTPUT,
            succeeds: false,
        },
        TestCase {
            desc: "Missing input",
            args: &["-i", "missing.wmf"],
            output: DEFAULT_OUTPUT,
            succeeds: false,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        for exists in [false, true] {
            let directory =
                create_directory(&format!("written_on_success_{i}_{exists}"));
            let output = directory.join(case.output);
            if exists {
                std::fs::write(&output, PREVIOUS_CONTENT).unwrap();
            }

            assert_eq!(
                run(&directory, case.args),
                case.succeeds,
                "case {i}: {}: output exists: {exists}",
                case.desc,
            );

            let content = std::fs::read_to_string(&output).ok();
            if case.succeeds {
                assert!(
                    content.is_some_and(|svg| svg.starts_with("<svg ")),
                    "case {i}: {}: output exists: {exists}",
                    case.desc,
                );
            } else {
                assert_eq!(
                    content.as_deref(),
                    exists.then_some(PREVIOUS_CONTENT),
                    "case {i}: {}: output exists: {exists}",
                    case.desc,
                );
            }
        }
    }
}

#[test]
fn quiet_and_verbose_exclude_each_other() {
    let directory = create_directory("quiet_and_verbose");

    let output =
        wmf_cli(&directory, &["-i", "valid.wmf", "--quiet", "--verbose"])
            .output()
            .unwrap();

    let log = stderr(&output);
    assert_eq!(output.status.code(), Some(2), "{log}");
    assert!(log.contains("cannot be used with"), "{log}");
    assert!(!directory.join(DEFAULT_OUTPUT).exists());
}

/// Whoever prepares a directory must not be able to choose which file gets
/// overwritten when somebody converts a metafile there.
#[cfg(unix)]
#[test]
fn symbolic_link_is_followed_only_if_named() {
    struct TestCase {
        desc: &'static str,
        args: &'static [&'static str],
        link: &'static str,
        succeeds: bool,
    }

    let cases = [
        TestCase {
            desc: "Default output",
            args: &["-i", "valid.wmf"],
            link: DEFAULT_OUTPUT,
            succeeds: false,
        },
        TestCase {
            desc: "Given output",
            args: &["-i", "valid.wmf", "-o", "link.svg"],
            link: "link.svg",
            succeeds: true,
        },
    ];

    for (i, case) in cases.iter().enumerate() {
        let directory = create_directory(&format!("symbolic_link_{i}"));
        let target = directory.join("target");
        std::fs::write(&target, PREVIOUS_CONTENT).unwrap();
        std::os::unix::fs::symlink(&target, directory.join(case.link)).unwrap();

        assert_eq!(
            run(&directory, case.args),
            case.succeeds,
            "case {i}: {}",
            case.desc,
        );
        assert_eq!(
            std::fs::read_to_string(&target).unwrap() != PREVIOUS_CONTENT,
            case.succeeds,
            "case {i}: {}: target was overwritten",
            case.desc,
        );
    }
}
