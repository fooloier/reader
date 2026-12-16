use reader::ReaderApp;

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;

fn main() -> anyhow::Result<()> {
    #[cfg(target_os = "linux")]
    {
        reader::configure_wayland();
        platform::set_components(reader::configure_text_rendering);
    }
    let options = platform::AppOptions {
        title: "Reader 阅读器".into(),
        app_id: "dev.reader.Reader".into(),
        size: (1100, 800),
        ..Default::default()
    };
    let mut root = platform::Root::of::<ReaderApp>()
        .tokens(ely_nsh_base::theme::tokens("orthographic").expect("ELY Orthographic theme"));
    for asset in ely_nsh_base::assets() {
        let is_font =
            asset.kind == nsh_core::element::AssetKind::Font || asset.uri.ends_with(".woff2");
        if is_font
            && let Some(path) = asset.source
            && let Ok(bytes) = std::fs::read(path)
        {
            root = root.font(bytes);
        }
    }
    let result = platform::run_app(platform::AppSource::Rust(root), options);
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
