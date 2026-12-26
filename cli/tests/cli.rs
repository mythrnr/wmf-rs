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
