//! `apk-thumbnailer` command-line entry point.
//!
//! Nautilus invokes it as `apk-thumbnailer <input> <output.png> <size>` inside
//! a bubblewrap sandbox. The settings app bakes options into the `Exec=` line of
//! the `.thumbnailer` file, so flags take precedence over the config file.

use std::path::PathBuf;

use apk_thumbnailer_core::{config, thumbnail, Config, Toolchain};
use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    name = "apk-thumbnailer",
    version,
    about = "Generate a thumbnail from an APK or Android bundle",
    long_about = None
)]
struct Args {
    /// APK, XAPK, APKS or APKM file to read.
    input: PathBuf,

    /// Destination PNG.
    output: PathBuf,

    /// Requested thumbnail size in pixels.
    #[arg(default_value_t = 256)]
    size: u32,

    /// Upper bound for the requested size (16-1024).
    #[arg(long, value_name = "PX")]
    max_size: Option<u32>,

    /// Refuse bundle base APKs larger than this many MiB.
    #[arg(long, value_name = "MIB")]
    bundle_max_mib: Option<u64>,

    /// Required free space before extracting a base APK, in MiB.
    #[arg(long, value_name = "MIB")]
    free_space_margin_mib: Option<u64>,

    /// Do not open XAPK/APKS/APKM bundles.
    #[arg(long)]
    no_bundles: bool,

    /// Print external commands and diagnostics to stderr.
    #[arg(long)]
    debug: bool,

    /// Config file to load instead of the default location.
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,

    /// Override the aapt2 executable.
    #[arg(long, value_name = "FILE")]
    aapt2: Option<PathBuf>,
}

fn main() {
    std::process::exit(run(Args::parse()));
}

fn run(args: Args) -> i32 {
    let mut settings = match args.config.as_deref() {
        Some(path) => match Config::load(path) {
            Ok(config) => config,
            Err(error) => {
                eprintln!("apk-thumbnailer: {error}");
                return 1;
            }
        },
        None => Config::load_default(),
    };
    config::apply_env(&mut settings);
    if let Some(value) = args.max_size {
        settings.max_thumbnail_size = value;
    }
    if let Some(value) = args.bundle_max_mib {
        settings.bundle_max_mib = value;
    }
    if let Some(value) = args.free_space_margin_mib {
        settings.free_space_margin_mib = value;
    }
    if args.no_bundles {
        settings.bundles = false;
    }
    if args.debug {
        settings.debug = true;
    }

    if !args.input.is_file() {
        eprintln!("apk-thumbnailer: input not found: {}", args.input.display());
        return 1;
    }
    if same_file(&args.input, &args.output) {
        eprintln!(
            "apk-thumbnailer: refusing to overwrite input file: {}",
            args.output.display()
        );
        return 1;
    }

    let mut tools = Toolchain::detect();
    if let Some(aapt2) = args.aapt2 {
        tools.aapt2 = aapt2;
    }

    let image = match thumbnail(&args.input, args.size, &settings, &tools) {
        Ok(image) => image,
        Err(error) => {
            if settings.debug {
                eprintln!("apk-thumbnailer: {error:?}");
            } else {
                eprintln!("apk-thumbnailer: {error}");
            }
            return 1;
        }
    };

    if let Some(parent) = args.output.parent() {
        if !parent.as_os_str().is_empty() {
            if let Err(error) = std::fs::create_dir_all(parent) {
                eprintln!("apk-thumbnailer: {error}");
                return 1;
            }
        }
    }
    match apk_thumbnailer_core::render::save_png(&image, &args.output) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("apk-thumbnailer: {error}");
            1
        }
    }
}

fn same_file(input: &std::path::Path, output: &std::path::Path) -> bool {
    if input == output {
        return true;
    }
    match (std::fs::canonicalize(input), std::fs::canonicalize(output)) {
        (Ok(input), Ok(output)) => input == output,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_overwrite_input() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let path = file.path().to_path_buf();
        let args = Args {
            input: path.clone(),
            output: path.clone(),
            size: 64,
            max_size: None,
            bundle_max_mib: None,
            free_space_margin_mib: None,
            no_bundles: false,
            debug: false,
            config: None,
            aapt2: None,
        };
        assert_eq!(run(args), 1);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    }

    #[test]
    fn parses_legacy_positional_arguments() {
        let args =
            Args::try_parse_from(["apk-thumbnailer", "/tmp/app.apk", "/tmp/icon.png", "256"])
                .unwrap();
        assert_eq!(args.size, 256);
        assert!(!args.no_bundles);
    }

    #[test]
    fn parses_settings_flags() {
        let args = Args::try_parse_from([
            "apk-thumbnailer",
            "app.xapk",
            "out.png",
            "512",
            "--max-size",
            "256",
            "--bundle-max-mib",
            "100",
            "--no-bundles",
            "--debug",
        ])
        .unwrap();
        assert_eq!(args.max_size, Some(256));
        assert_eq!(args.bundle_max_mib, Some(100));
        assert!(args.no_bundles);
        assert!(args.debug);
    }
}
