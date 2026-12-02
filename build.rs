fn main() {
    let config = slint_build::CompilerConfiguration::new()
        // L'app est toujours sombre : les widgets standards ne doivent pas suivre le thème clair de Windows.
        .with_style("fluent-dark".into())
        .with_bundled_translations("lang")
        // Le .po n'a pas de msgctxt : sans cette option, Slint cherche chaque texte
        // sous le nom du composant et aucune traduction n'est trouvée.
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app-window.slint", config)
        .expect("Slint UI compilation failed");
    // Recompiler aussi quand seules les traductions changent.
    println!("cargo:rerun-if-changed=lang/fr/LC_MESSAGES/streamdeck.po");

    // Icône du .exe (vue dans l'Explorateur, les raccourcis et l'installeur).
    // L'icône de la fenêtre / barre des tâches est définie dans app-window.slint.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        println!("cargo:rerun-if-changed=ui/icons/app.ico");
        let mut res = winresource::WindowsResource::new();
        res.set_icon("ui/icons/app.ico")
            .set("ProductName", "Streamdeck")
            .set("FileDescription", "Streamdeck")
            .set("CompanyName", "Streamdeck");
        if let Err(e) = res.compile() {
            // Sans le SDK Windows (rc.exe), on compile quand même, juste sans icône de fichier.
            println!("cargo:warning=icône du .exe non intégrée : {e}");
        }
    }
}
