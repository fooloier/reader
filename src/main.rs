use nsh_platform_linux::{
    AppOptions, AppSource, Root, gtk4::glib::ExitCode, run_app, set_components,
};
use reader::ReaderApp;

fn main() -> anyhow::Result<()> {
    reader::configure_wayland();
    set_components(reader::configure_text_rendering);
    let options = AppOptions {
        title: "Reader 阅读器".into(),
        app_id: "dev.reader.Reader".into(),
        size: (1100, 800),
        ..Default::default()
    };
    let mut root = Root::of::<ReaderApp>().tokens(reader::reader_tokens());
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
    let result = run_app(AppSource::Rust(root), options);
    anyhow::ensure!(result == ExitCode::SUCCESS, "Reader 退出：{result:?}");
    Ok(())
}
