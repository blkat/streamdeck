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
}
