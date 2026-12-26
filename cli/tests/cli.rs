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
    std::process::Command::new(env!("CARGO_BIN_EXE_wmf-cli"))
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap()
        .status
        .success()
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
            .stdout(std::process::Stdio::null())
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
