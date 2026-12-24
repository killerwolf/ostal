//! Le `curl` du système, en sous-processus : le chemin réseau commun de la box (`wifi/bbox.rs`), des
//! extensions (`extensions/`) et des webhooks (`automation.rs`). Un environnement **vide** (ni proxy hérité, ni `~/.curlrc`),
//! l'adresse et les secrets par l'entrée standard (`-K -`, jamais en argument : visibles dans `ps`),
//! des schémas permis explicites (aussi après redirection), un délai et une taille bornés.

use std::io::Write as _;
use std::process::Stdio;
use std::time::Duration;

use crate::descriptions::api::curl_command;

/// Pas de réponse exploitable : `curl` introuvable, échec, délai, réponse trop grosse ou illisible.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CurlError;

/// Une réponse : statut, cookies posés (`nom=valeur`), corps ; et, pour qui suit les redirections
/// à la main (`extensions/gazpar.rs`), l'en-tête `Location` et les `Set-Cookie` entiers (avec leurs
/// attributs, dont `Domain`).
pub(crate) struct Reply {
    pub(crate) status: u16,
    pub(crate) cookies: Vec<String>,
    pub(crate) body: Vec<u8>,
    pub(crate) location: Option<String>,
    pub(crate) set_cookies: Vec<String>,
    /// L'en-tête `Content-Type`, tel quel (pour le diagnostic de `extensions/gazpar.rs`).
    pub(crate) content_type: Option<String>,
}

/// Lance `curl` avec cette configuration et rend la réponse. `proto` : les schémas permis
/// (`=http,https` pour la box, `=https` pour Internet).
pub(crate) fn run(
    config: &str,
    timeout: Duration,
    proto: &str,
    max_bytes: usize,
) -> Result<Reply, CurlError> {
    let output = spawn(
        config,
        timeout,
        proto,
        &["-i", "--max-filesize", &max_bytes.to_string()],
    )?;
    if !output.status.success() {
        return Err(CurlError);
    }
    parse_reply(&output.stdout).ok_or(CurlError)
}

/// Comme [`run`], pour qui ne veut que le statut (les webhooks) : le corps de la réponse est jeté,
/// quelle que soit sa taille. `Err` : pourquoi il n'y a pas de réponse, sans jamais citer
/// l'adresse (elle peut porter une clé).
pub(crate) fn run_status(
    config: &str,
    timeout: Duration,
    proto: &str,
) -> Result<u16, &'static str> {
    let output = spawn(
        config,
        timeout,
        proto,
        &["-o", "/dev/null", "-w", "%{http_code}"],
    )
    .map_err(|_| "appel impossible")?;
    if !output.status.success() {
        return Err(match output.status.code() {
            Some(5 | 6) => "adresse introuvable",
            Some(7) => "connexion refusée",
            Some(28) => "pas de réponse à temps",
            Some(35 | 51 | 53 | 54 | 58 | 59 | 60 | 77) => "certificat ou liaison HTTPS refusés",
            _ => "pas de réponse exploitable",
        });
    }
    String::from_utf8_lossy(&output.stdout)
        .trim()
        .parse()
        .map_err(|_| "pas de réponse exploitable")
}

/// Le `curl` commun : `-q` en premier (ignore `~/.curlrc`), la configuration par l'entrée standard.
fn spawn(
    config: &str,
    timeout: Duration,
    proto: &str,
    output: &[&str],
) -> Result<std::process::Output, CurlError> {
    let mut child = curl_command()
        .args([
            "-q",
            "-sS",
            "-m",
            &timeout.as_secs().max(1).to_string(),
            "--connect-timeout",
            "5",
            "--proto",
            proto,
            "--proto-redir",
            proto,
            "-g",
            "--noproxy",
            "*",
        ])
        .args(output)
        .args(["-K", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| CurlError)?;
    if let Some(mut stdin) = child.stdin.take() {
        if stdin.write_all(config.as_bytes()).is_err() {
            let _ = child.kill();
            let _ = child.wait();
            return Err(CurlError);
        }
    }
    child.wait_with_output().map_err(|_| CurlError)
}

/// Une valeur entre guillemets pour un fichier de configuration de `curl`, **avec** échappement
/// de `"` et de `\` (ce que `descriptions::api::quoted` refuse) : pour un corps JSON ou un
/// formulaire. `None` : caractère de contrôle (hors tabulation, saut de ligne et retour chariot,
/// qui s'écrivent `\t`, `\n`, `\r`), jamais envoyé à `curl`.
pub(crate) fn quote(value: &str) -> Option<String> {
    quoted(value, false)
}

/// Comme [`quote`], pour un corps : un caractère de contrôle (un texte collé, un nom reçu) y est
/// permis, et part tel quel. Seul le caractère nul est refusé : `curl` y couperait le corps.
fn quote_body(value: &str) -> Option<String> {
    quoted(value, true)
}

fn quoted(value: &str, controls: bool) -> Option<String> {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() && (c == '\0' || !controls) => return None,
            c => out.push(c),
        }
    }
    out.push('"');
    Some(out)
}

/// Un en-tête ou un corps ne doit pas pouvoir ajouter une ligne à la configuration : `quote`
/// écrit tout sur une seule ligne, mais un nom d'en-tête ou une méthode viennent de ce code.
pub(crate) struct Call<'a> {
    pub(crate) method: &'a str,
    pub(crate) url: &'a str,
    pub(crate) headers: &'a [String],
    /// Le corps, envoyé tel quel (`data-raw` : jamais lu comme un nom de fichier).
    pub(crate) body: Option<&'a str>,
}

impl Call<'_> {
    /// La configuration `-K` de l'appel. `None` : une valeur refusée par [`quote`] ou [`quote_body`].
    pub(crate) fn config(&self) -> Option<String> {
        let mut text = format!("url = {}\n", quote(self.url)?);
        text.push_str(&format!("request = {}\n", quote(self.method)?));
        for header in self.headers {
            text.push_str(&format!("header = {}\n", quote(header)?));
        }
        text.push_str("header = \"Expect:\"\n");
        if let Some(body) = self.body {
            text.push_str(&format!("data-raw = {}\n", quote_body(body)?));
        }
        Some(text)
    }
}

/// Sépare la sortie de `curl -i` : statut, cookies et corps (les réponses 1xx sont passées).
pub(crate) fn parse_reply(output: &[u8]) -> Option<Reply> {
    let mut rest = output;
    loop {
        let end = rest.windows(4).position(|w| w == b"\r\n\r\n")?;
        let head = String::from_utf8_lossy(&rest[..end]).into_owned();
        let body = &rest[end + 4..];
        let mut lines = head.lines();
        let status: u16 = lines.next()?.split_whitespace().nth(1)?.parse().ok()?;
        if (100..200).contains(&status) {
            rest = body;
            continue;
        }
        let headers: Vec<(&str, &str)> = lines
            .filter_map(|l| l.split_once(':'))
            .map(|(k, v)| (k.trim(), v.trim()))
            .collect();
        let set_cookies: Vec<String> = headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("set-cookie"))
            .map(|(_, v)| v.to_string())
            .collect();
        let cookies = set_cookies
            .iter()
            .filter_map(|v| {
                let pair = v.split(';').next()?.trim();
                (pair.contains('=') && !pair.starts_with('=')).then(|| pair.to_string())
            })
            .collect();
        let location = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("location"))
            .map(|(_, v)| v.to_string())
            .filter(|v| !v.is_empty());
        let content_type = headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("content-type"))
            .map(|(_, v)| v.to_string())
            .filter(|v| !v.is_empty());
        return Some(Reply {
            status,
            cookies,
            body: body.to_vec(),
            location,
            set_cookies,
            content_type,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_gives_status_cookies_and_body() {
        let raw = b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 200 OK\r\nSet-Cookie: BBOX_ID=abc123; Path=/; HttpOnly\r\nset-cookie: other=1\r\n\r\n{\"x\":1}";
        let reply = parse_reply(raw).unwrap();
        assert_eq!(reply.status, 200);
        assert_eq!(reply.cookies, vec!["BBOX_ID=abc123", "other=1"]);
        assert_eq!(reply.body, b"{\"x\":1}");
        assert_eq!(reply.location, None);
        assert_eq!(reply.content_type, None);
        assert_eq!(
            reply.set_cookies,
            vec!["BBOX_ID=abc123; Path=/; HttpOnly", "other=1"]
        );
        assert!(parse_reply(b"n'importe quoi").is_none());
        let moved = parse_reply(
            b"HTTP/2 302\r\nlocation: https://exemple.invalid/a?b=1\r\ncontent-type: text/html; charset=utf-8\r\n\r\n",
        )
        .unwrap();
        assert_eq!(
            moved.content_type.as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(moved.status, 302);
        assert_eq!(
            moved.location.as_deref(),
            Some("https://exemple.invalid/a?b=1")
        );
    }
}
