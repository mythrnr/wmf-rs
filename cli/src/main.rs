use clap::Parser;
use tracing_subscriber::{
    EnvFilter,
    fmt::{format::FmtSpan, time::UtcTime},
};

/// Command-line for converting wmf to svg.
///
/// # Example
///
/// ```sh
/// wmf-cli --input sample.wmf --output out.svg --verbose
/// wmf-cli -i sample.wmf -o out.svg --quiet
/// ```
#[derive(Clone, Debug, Parser)]
#[clap(author, version, about, long_about = None)]
struct Cli {
    /// The WMF file path to convert to SVG
    #[arg(short, long)]
    input: String,
    /// The destination file path to save converted SVG
    #[arg(short, long, default_value = Self::DEFAULT_OUTPUT)]
    output: String,
    /// Omit logs except error log
    #[arg(short, long, conflicts_with = "verbose")]
    quiet: bool,
    /// Print debug logs (cannot be used with --quiet)
    #[arg(long)]
    verbose: bool,
}

impl Cli {
    const DEFAULT_OUTPUT: &str = "output.svg";

    /// Converts the input file and writes the output file, which is not
    /// touched unless the conversion succeeds.
    fn convert(&self) -> Result<(), Box<dyn std::error::Error>> {
        let wmf = self.read_input()?;
        let svg = wmf_core::converter::convert_to_svg(wmf.as_slice())?;

        if self.output == Self::DEFAULT_OUTPUT {
            return Self::write_default_output(&svg);
        }

        // Not `std::fs::write`, which does not tell a file that could not be
        // opened, and still has its content, from one that was truncated.
        let mut file = std::fs::File::create(&self.output).map_err(|err| {
            format!("failed to create {}: {err}", self.output)
        })?;
        // A pipe, a device or a link like `/dev/stdout` must not be removed.
        // `file.metadata()` would describe the target of a link.
        let is_document = std::fs::symlink_metadata(&self.output)
            .is_ok_and(|metadata| metadata.is_file());

        std::io::Write::write_all(&mut file, &svg).map_err(|err| {
            // Do not leave a truncated document behind. The error that caused
            // it is the one to report.
            if is_document {
                let _ = std::fs::remove_file(&self.output);
            }

            format!("failed to write {}: {err}", self.output)
        })?;

        Ok(())
    }

    /// Whether the output leads to the regular file that was opened as the
    /// input, also through links.
    ///
    /// The opened file is compared instead of its path, because on macOS the
    /// metadata of `/dev/stdin` does not identify the file behind it.
    #[cfg(unix)]
    fn is_output(&self, input: &std::fs::File) -> bool {
        use std::os::unix::fs::MetadataExt;

        let id = |metadata: std::io::Result<std::fs::Metadata>| {
            metadata
                .ok()
                .filter(std::fs::Metadata::is_file)
                .map(|metadata| (metadata.dev(), metadata.ino()))
        };

        id(input.metadata()).is_some_and(|input| {
            id(std::fs::metadata(&self.output)) == Some(input)
        })
    }

    /// Whether the input and the output are the same file. Hard links are not
    /// recognized: the standard library offers no stable file identity on
    /// these platforms.
    #[cfg(not(unix))]
    fn is_output(&self, _input: &std::fs::File) -> bool {
        std::fs::canonicalize(&self.input).is_ok_and(|input| {
            std::fs::canonicalize(&self.output)
                .is_ok_and(|output| input == output)
        })
    }

    /// Reads the input file, unless writing the output would destroy it.
    fn read_input(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        let read_error = |err: std::io::Error| {
            format!("failed to read {}: {err}", self.input)
        };

        let mut file = std::fs::File::open(&self.input).map_err(read_error)?;

        if self.is_output(&file) {
            return Err("--input and --output must be different files".into());
        }

        let mut wmf = vec![];
        std::io::Read::read_to_end(&mut file, &mut wmf).map_err(read_error)?;

        Ok(wmf)
    }

    /// Writes `svg` to a new file that then takes the place of the default
    /// output.
    ///
    /// Nobody asked for the default name to be written, so whoever prepared
    /// the directory could use a link to have another file overwritten.
    /// Renaming replaces a link, even one that appears at the last moment,
    /// while opening the name would write to the target of the link.
    fn write_default_output(
        svg: &[u8],
    ) -> Result<(), Box<dyn std::error::Error>> {
        if std::fs::symlink_metadata(Self::DEFAULT_OUTPUT)
            .is_ok_and(|metadata| metadata.is_symlink())
        {
            return Err(format!(
                "{} is a symbolic link, name the output file with --output",
                Self::DEFAULT_OUTPUT,
            )
            .into());
        }

        // The process id alone is often the same in containers, where a file
        // that was left behind would then block every later run.
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos();
        let temporary = format!(
            ".{}.{}-{nanos}.tmp",
            Self::DEFAULT_OUTPUT,
            std::process::id(),
        );
        // Unlike `std::fs::write`, this fails if there is a file or a link.
        let mut file = std::fs::File::create_new(&temporary)
            .map_err(|err| format!("failed to create {temporary}: {err}"))?;

        std::io::Write::write_all(&mut file, svg)
            .and_then(|()| {
                // Windows does not rename a file that is open.
                drop(file);
                std::fs::rename(&temporary, Self::DEFAULT_OUTPUT)
            })
            .map_err(|err| {
                let _ = std::fs::remove_file(&temporary);

                format!("failed to write {}: {err}", Self::DEFAULT_OUTPUT)
            })?;

        Ok(())
    }
}

/// Main entry point for wmf-cli.
///
/// Reads a WMF file, converts it to SVG, and writes the result to the output
/// file. Errors are logged to standard error and end the process with exit
/// code 1.
fn main() {
    let cli = Cli::parse();

    let env_filter = {
        let level = if cli.verbose {
            "debug"
        } else if cli.quiet {
            "error"
        } else {
            "info"
        };

        EnvFilter::from_default_env()
            // Without a directive of its own, this crate loses even its
            // errors when `RUST_LOG` names other targets only.
            .add_directive(
                format!("wmf_cli={level}").parse().expect("should be parsed"),
            )
            .add_directive(
                format!("wmf_core={level}").parse().expect("should be parsed"),
            )
    };

    tracing_subscriber::fmt::fmt()
        // .pretty()
        .with_ansi(false)
        .with_file(true)
        .with_line_number(true)
        .with_span_events(FmtSpan::CLOSE)
        .with_target(true)
        .with_timer(UtcTime::rfc_3339())
        // Logs must not share a stream with an SVG that goes to stdout.
        .with_writer(std::io::stderr)
        // A failed write to the log would be reported with `eprintln!`, which
        // panics when stderr itself is closed, as in `2>&1 | head -1`.
        .log_internal_errors(false)
        .with_env_filter(env_filter)
        .init();

    let _span = tracing::info_span!("main", input = %cli.input).entered();

    if let Err(err) = cli.convert() {
        tracing::error!(%err);
        std::process::exit(1);
    }

    tracing::info!("Converted successfully.");
}
