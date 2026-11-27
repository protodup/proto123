//! Hand-written CLI argument parser (contracts/native-cli.md).

use crate::http::PushMethod;
use proto123_engine::url::Url;
use proto123_theme::{GlyphSet, ThemeId};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliAction {
    Run {
        theme: Option<ThemeId>,
        glyphs: Option<GlyphSet>,
        /// The one positional argument: a path, or an `http(s)` address, loaded at startup.
        startup: Option<String>,
        push: Option<PushOptions>,
    },
    Help,
    Version,
}

/// The Push Server options as typed. The token is not read here: `token_env` names the variable,
/// and the loop reads it once at startup (FR-040).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushOptions {
    pub url: String,
    pub method: PushMethod,
    pub token_env: Option<String>,
}

pub const USAGE: &str = "\
Usage: proto123-term [OPTIONS] [FILE|URL]

Options:
  --theme <high-contrast|console16|mono>  Override detected color theme
  --glyphs <box|ascii>                    Override detected border glyph set
  --push-url <URL>                        Enable File → Push Server to this http(s) endpoint
  --push-method <PUT|POST>                Method for --push-url (default PUT)
  --push-token-env <VAR>                  Send \"Authorization: Bearer $VAR\" when VAR is set
  -h, --help                              Show this help message
  -V, --version                           Show version";

const THEME_HINT: &str = "high-contrast, console16, or mono";
const GLYPH_HINT: &str = "box or ascii";

pub fn parse_args<'a>(args: impl IntoIterator<Item = &'a str>) -> Result<CliAction, String> {
    let mut theme: Option<ThemeId> = None;
    let mut glyphs: Option<GlyphSet> = None;
    let mut startup: Option<String> = None;
    let mut push_url: Option<String> = None;
    let mut push_method: Option<PushMethod> = None;
    let mut push_token_env: Option<String> = None;
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        // `--name=value` and `--name value` are both accepted.
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value)),
            _ => (arg, None),
        };
        match name {
            "-h" | "--help" => return Ok(CliAction::Help),
            "-V" | "--version" => return Ok(CliAction::Version),
            "--theme" => {
                let val = value_of(name, inline, &mut iter, THEME_HINT)?;
                theme =
                    Some(ThemeId::parse(val).ok_or_else(|| {
                        format!("unknown --theme {val:?} (expected {THEME_HINT})")
                    })?);
            }
            "--glyphs" => {
                let val = value_of(name, inline, &mut iter, GLYPH_HINT)?;
                glyphs =
                    Some(GlyphSet::parse(val).ok_or_else(|| {
                        format!("unknown --glyphs {val:?} (expected {GLYPH_HINT})")
                    })?);
            }
            "--push-url" => {
                let val = value_of(name, inline, &mut iter, "an absolute http or https address")?;
                if Url::parse(val).is_err() {
                    return Err(format!(
                        "--push-url must be an absolute http or https address, got {val:?}"
                    ));
                }
                push_url = Some(val.to_owned());
            }
            "--push-method" => {
                let val = value_of(name, inline, &mut iter, "PUT or POST")?;
                push_method = Some(PushMethod::parse(val).ok_or_else(|| {
                    format!("unknown --push-method {val:?} (expected PUT or POST)")
                })?);
            }
            "--push-token-env" => {
                let val = value_of(name, inline, &mut iter, "an environment variable name")?;
                push_token_env = Some(val.to_owned());
            }
            other if other.starts_with('-') => {
                return Err(format!("unknown option {other:?}\n{USAGE}"));
            }
            file_or_url => {
                if startup.is_some() {
                    return Err(format!(
                        "unexpected extra argument {file_or_url:?}: only one FILE|URL is accepted"
                    ));
                }
                startup = Some(file_or_url.to_owned());
            }
        }
    }
    let push = match (push_url, push_method, push_token_env) {
        (Some(url), method, token_env) => Some(PushOptions {
            url,
            method: method.unwrap_or(PushMethod::Put),
            token_env,
        }),
        (None, None, None) => None,
        _ => {
            return Err(
                "--push-method and --push-token-env need --push-url (see --help)".to_owned(),
            );
        }
    };
    Ok(CliAction::Run {
        theme,
        glyphs,
        startup,
        push,
    })
}

/// The value of an option: the text after `=`, or the next argument.
fn value_of<'a>(
    name: &str,
    inline: Option<&'a str>,
    iter: &mut impl Iterator<Item = &'a str>,
    expected: &str,
) -> Result<&'a str, String> {
    match inline {
        Some(value) => Ok(value),
        None => iter
            .next()
            .ok_or_else(|| format!("missing value for {name} (expected {expected})")),
    }
}
