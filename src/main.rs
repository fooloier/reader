use reader::app::{Boot, ReaderApp};
use reader_runtime::{AppPaths, Library};

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

fn main() -> anyhow::Result<()> {
    let paths = AppPaths::native()?;
    ReaderApp::boot(Boot::load(Library::open(paths)?)?);
    let options = platform::AppOptions {
        title: "Reader 阅读器".into(),
        app_id: "dev.reader.Reader".into(),
        size: (1100, 800),
        ..Default::default()
    };
    let result = platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<ReaderApp>()),
        options,
    );
    #[cfg(target_os = "linux")]
    anyhow::ensure!(
        result == platform::gtk4::glib::ExitCode::SUCCESS,
        "Reader 退出：{result:?}"
    );
    #[cfg(not(target_os = "linux"))]
    anyhow::ensure!(
        result == std::process::ExitCode::SUCCESS,
        "Reader 退出：{result:?}"
    );
    Ok(())
}
