//! La version que le serveur annonce à ses clients. `CARGO_PKG_VERSION` ne porte pas le suffixe d'une
//! pré-version (« 2.1.0 » pour `v2.1.0-rc.10`) : la CI donne le nom complet à la compilation par la
//! variable d'environnement `OSTAL_VERSION`. Sans elle (compilation locale), celle de Cargo.toml.
//! C'est un texte à afficher : la compatibilité se décide sur `protocol_version`.

/// « 2.1.0-rc.10 », ou « 2.1.0 » pour une version stable.
pub fn full() -> &'static str {
    from(option_env!("OSTAL_VERSION"), env!("CARGO_PKG_VERSION"))
}

fn from(tag: Option<&'static str>, package: &'static str) -> &'static str {
    tag.map(|t| t.trim().trim_start_matches('v'))
        .filter(|t| !t.is_empty())
        .unwrap_or(package)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pre_release_number_is_kept() {
        assert_eq!(from(Some("2.1.0-rc.10"), "2.1.0"), "2.1.0-rc.10");
        assert_eq!(from(Some("v2.1.0-rc.10"), "2.1.0"), "2.1.0-rc.10");
        assert_eq!(from(Some("2.1.0"), "2.1.0"), "2.1.0");
    }

    #[test]
    fn a_local_build_says_the_crate_version() {
        assert_eq!(from(None, "2.1.0"), "2.1.0");
        assert_eq!(from(Some(" "), "2.1.0"), "2.1.0");
    }
}
