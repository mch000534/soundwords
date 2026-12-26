use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::Path;

use anyhow::Result;
use security_framework::passwords;
use serde::{Deserialize, Serialize};

use crate::audio::Source;
use crate::dictation;
use crate::direction;
use crate::files::create_private;
use crate::jobs;
use crate::language::Language;
use crate::llm::{Endpoint, Guide, Provider, Term};
use crate::prompter;
use crate::records;
use crate::session::EngineKind;
use crate::shortcuts::Shortcuts;

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Display {
    Source,
    Translation,
    #[default]
    Both,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Account {
    /// Only used by self-hosted providers; the others have a fixed address.
    pub url: String,
    pub model: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    pub font: String,
    pub size: f64,
    pub weight: u16,
    pub color: String,
    pub outline_color: String,
    pub outline_width: f64,
    pub translation_font: String,
    pub translation_size: f64,
    pub translation_weight: u16,
    pub translation_color: String,
    pub translation_outline_color: String,
    pub translation_outline_width: f64,
    pub background_color: String,
    pub background_opacity: f64,
    /// Fraction of the screen's width.
    pub width: f64,
    /// How many captions stay on screen.
    pub captions: u8,
    /// The same for captions at a side of the screen.
    pub side_width: f64,
    pub side_captions: u8,
    /// Size of the text there, as a fraction of `size` and `translation_size`.
    pub side_scale: f64,
    /// Seconds of silence before the captions disappear.
    pub clear_after: f64,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            font: "PingFang HK".into(),
            size: 40.0,
            weight: 600,
            color: "#ffffff".into(),
            outline_color: "#000000".into(),
            outline_width: 3.0,
            translation_font: "PingFang HK".into(),
            translation_size: 40.0,
            translation_weight: 600,
            translation_color: "#ffffff".into(),
            translation_outline_color: "#000000".into(),
            translation_outline_width: 3.0,
            background_color: "#000000".into(),
            background_opacity: 0.0,
            width: 0.8,
            captions: 2,
            side_width: 0.25,
            side_captions: 12,
            side_scale: 0.6,
            clear_after: 8.0,
        }
    }
}

/// Instructions for the AI that the user switches on for one kind of occasion.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub id: String,
    pub name: String,
    pub prompt: String,
}

/// Which edge of the screen the captions are at. At the sides, they are a column with more of what was
/// said before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

impl Place {
    pub fn side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

/// Where the user has dragged the captions, in screen points: the middle of their top edge, or of the
/// bottom one for `Place::Bottom`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub language: Language,
    /// Whether the app has made itself open at login, which it does once. macOS knows whether it still does.
    pub login_item_set: bool,
    /// Whether to ask GitHub for new versions.
    pub check_updates: bool,
    /// The version the user does not want to hear about.
    pub skipped_update: String,
    pub shortcuts: Shortcuts,
    pub engine: EngineKind,
    /// What is spoken, for Apple's engine; the others find out by themselves.
    pub locale: String,
    /// Link to the Hugging Face model for `EngineKind::Mlx`; empty means the default.
    pub mlx_model: String,
    pub source: Source,
    pub microphone: Option<String>,
    /// Steps above or below the microphone's own level; see `Sensitivity`.
    pub sensitivity: i32,
    /// Whether macOS takes noise out of what the microphone hears.
    pub isolate_voice: bool,
    pub display: Display,
    /// One of the presets in `llm`, or any language the user typed.
    pub target: String,
    /// What captions that are already in `target` are translated into, so that two people can talk in
    /// different languages; empty for nothing special.
    pub back: String,
    /// How many earlier captions the LLM gets to see.
    pub history: usize,
    /// How many of the latest captions still get translated when the LLM cannot keep up.
    pub backlog: usize,
    /// The user's own additions to every system prompt, whatever the scene.
    pub prompt: String,
    /// `None` until the user first picks or changes one: the settings window has the ones to start with.
    pub scenes: Option<Vec<Scene>>,
    /// The `Scene::id` in use; empty for none.
    pub scene: String,
    /// As typed in the settings window, so entries may still be incomplete.
    pub glossary: Vec<Term>,
    pub provider: Provider,
    pub save_audio: bool,
    pub save_text: bool,
    /// User-selected recording folder; `None` uses the app data folder.
    pub recordings_dir: Option<String>,
    pub accounts: HashMap<Provider, Account>,
    /// Keys of older versions that still have to be moved, and the `key_name` each belongs to. `None` until that
    /// has been looked at; see `file_keys_by_address`.
    pub key_moves: Option<HashMap<Provider, String>>,
    pub dictation: dictation::Options,
    /// For transcribing files.
    pub files: jobs::Options,
    pub records: records::Options,
    pub prompter: prompter::Options,
    pub style: Style,
    pub place: Place,
    /// `None` until the user drags them away from `place`.
    pub position: Option<Position>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: Language::default(),
            login_item_set: false,
            check_updates: true,
            skipped_update: String::new(),
            shortcuts: Shortcuts::default(),
            engine: EngineKind::default(),
            locale: "zh-HK".into(),
            mlx_model: String::new(),
            source: Source::default(),
            microphone: None,
            sensitivity: 0,
            isolate_voice: false,
            display: Display::default(),
            target: "written".into(),
            back: String::new(),
            history: 3,
            backlog: 3,
            prompt: String::new(),
            scenes: None,
            scene: String::new(),
            glossary: Vec::new(),
            provider: Provider::default(),
            save_audio: false,
            save_text: false,
            recordings_dir: None,
            accounts: HashMap::new(),
            key_moves: None,
            dictation: dictation::Options::default(),
            files: jobs::Options::default(),
            records: records::Options::default(),
            prompter: prompter::Options::default(),
            style: Style::default(),
            place: Place::default(),
            position: None,
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let Ok(json) = fs::read(path) else {
            return Self::default();
        };
        match serde_json::from_slice(&json) {
            Ok(settings) => settings,
            Err(_) => {
                // Keep the unreadable file so a bad write never silently loses the user's setup.
                let backup = path.with_extension("corrupt.json");
                let _ = fs::rename(path, backup);
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let draft = path.with_extension("tmp");
        create_private(&draft)?.write_all(&serde_json::to_vec_pretty(self)?)?;
        Ok(fs::rename(draft, path)?)
    }

    /// The user's instructions for everything the AI does: the general ones, then those of the scene in use.
    pub fn instructions(&self) -> String {
        let scene = self
            .scenes
            .iter()
            .flatten()
            .find(|scene| !self.scene.is_empty() && scene.id == self.scene)
            .map_or("", |scene| scene.prompt.trim());
        format!("{}\n\n{scene}", self.prompt.trim())
            .trim()
            .to_owned()
    }

    /// The translator's instructions, leaving out dictionary entries that are not filled in yet.
    pub fn guide(&self) -> Guide {
        let glossary = self
            .glossary
            .iter()
            .map(|term| Term {
                source: term.source.trim().to_owned(),
                translation: term.translation.trim().to_owned(),
            })
            .filter(|term| !term.source.is_empty() && !term.translation.is_empty())
            .collect();
        let back = if direction::same(&self.target, &self.back) {
            String::new()
        } else {
            self.back.clone()
        };
        Guide {
            target: self.target.clone(),
            back,
            prompt: self.instructions(),
            glossary,
        }
    }

    /// The address of a provider's server.
    fn url(&self, provider: Provider) -> &str {
        let account = self.accounts.get(&provider);
        let own = account.map_or("", |account| account.url.trim());
        if provider.self_hosted() && !own.is_empty() {
            own
        } else {
            provider.default_url()
        }
    }

    /// What a provider's key is filed under. The user's own servers have one for each address, as the key for
    /// one must not go to another.
    pub fn key_name(&self, provider: Provider) -> String {
        let name = format!("{provider:?}").to_lowercase();
        if !provider.self_hosted() {
            return name;
        }
        let url = self.url(provider);
        let url = reqwest::Url::parse(url).map_or_else(|_| url.to_owned(), String::from);
        format!("{name} {}", url.trim_end_matches('/'))
    }

    /// The LLM that captions are sent to, as `Endpoint::receiver`, or `None` if only the original is shown.
    pub fn captions_go_to(&self) -> Option<String> {
        (self.display != Display::Source).then(|| self.endpoint(None).receiver())
    }

    pub fn endpoint(&self, key: Option<String>) -> Endpoint {
        let account = self
            .accounts
            .get(&self.provider)
            .cloned()
            .unwrap_or_default();
        let url = self.url(self.provider).to_owned();
        Endpoint {
            provider: self.provider,
            url,
            model: account.model.trim().to_owned(),
            key,
        }
    }
}

const KEYCHAIN_SERVICE: &str = "local.st.captions";

/// `name` is from `Settings::key_name`.
pub fn load_key(name: &str) -> Option<String> {
    find_key(name).ok().flatten()
}

/// Returns `None` if there is no such key, and an error if macOS would not say.
fn find_key(name: &str) -> Result<Option<String>> {
    const NOT_FOUND: i32 = -25300;
    match passwords::get_generic_password(KEYCHAIN_SERVICE, name) {
        Ok(key) => Ok(Some(String::from_utf8(key)?)),
        Err(error) if error.code() == NOT_FOUND => Ok(None),
        Err(error) => Err(error.into()),
    }
}

pub fn store_key(name: &str, key: &str) -> Result<()> {
    Ok(passwords::set_generic_password(
        KEYCHAIN_SERVICE,
        name,
        key.as_bytes(),
    )?)
}

pub fn delete_key(name: &str) -> Result<()> {
    Ok(passwords::delete_generic_password(KEYCHAIN_SERVICE, name)?)
}

/// Where API keys are kept, which tests replace.
trait Keys {
    fn find(&self, name: &str) -> Result<Option<String>>;
    fn store(&mut self, name: &str, key: &str) -> Result<()>;
    fn delete(&mut self, name: &str) -> Result<()>;
}

struct Keychain;

impl Keys for Keychain {
    fn find(&self, name: &str) -> Result<Option<String>> {
        find_key(name)
    }
    fn store(&mut self, name: &str, key: &str) -> Result<()> {
        store_key(name, key)
    }
    fn delete(&mut self, name: &str) -> Result<()> {
        delete_key(name)
    }
}

impl Settings {
    /// Up to v0.12.0, the user's own servers had one key whatever their address. It belongs to the address that
    /// was set when a version that files them by address first ran. That is written down before anything is
    /// moved, as the Keychain can refuse and the user can change the address before the next try.
    pub fn file_keys_by_address(&mut self, path: &Path) {
        if self.key_moves.is_none() {
            self.key_moves = Some(self.plan_key_moves());
            // If this fails, the plan is saved with the next change of the settings.
            if self.save(path).is_err() {
                return;
            }
        }
        if self.move_keys(&mut Keychain) {
            // If this fails, the next start finds nothing left to move.
            let _ = self.save(path);
        }
    }

    fn plan_key_moves(&self) -> HashMap<Provider, String> {
        [Provider::Ollama, Provider::Custom]
            .into_iter()
            // Without an account, the user has never set it up.
            .filter(|provider| self.accounts.contains_key(provider))
            .map(|provider| (provider, self.key_name(provider)))
            .collect()
    }

    /// Returns whether any move is done. The others stay planned.
    fn move_keys(&mut self, keys: &mut impl Keys) -> bool {
        let Some(moves) = &mut self.key_moves else {
            return false;
        };
        let planned = moves.len();
        moves.retain(|provider, name| {
            let old = format!("{provider:?}").to_lowercase();
            move_key(keys, &old, name).is_err()
        });
        moves.len() < planned
    }
}

fn move_key(keys: &mut impl Keys, old: &str, new: &str) -> Result<()> {
    let Some(key) = keys.find(old)? else {
        return Ok(());
    };
    // One that is there already is newer, or the same.
    if keys.find(new)?.is_none() {
        keys.store(new, &key)?;
    }
    keys.delete(old)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct FakeKeys {
        kept: HashMap<String, String>,
        locked: bool,
        /// Refuses to delete.
        stuck: bool,
    }

    impl Keys for FakeKeys {
        fn find(&self, name: &str) -> Result<Option<String>> {
            anyhow::ensure!(!self.locked, "locked");
            Ok(self.kept.get(name).cloned())
        }
        fn store(&mut self, name: &str, key: &str) -> Result<()> {
            anyhow::ensure!(!self.locked, "locked");
            self.kept.insert(name.into(), key.into());
            Ok(())
        }
        fn delete(&mut self, name: &str) -> Result<()> {
            anyhow::ensure!(!self.locked && !self.stuck, "locked");
            self.kept.remove(name);
            Ok(())
        }
    }

    #[test]
    fn an_older_key_only_ever_moves_to_the_address_it_was_for() {
        let at = |url: &str| {
            let account = Account {
                url: url.into(),
                ..Account::default()
            };
            HashMap::from([(Provider::Custom, account)])
        };
        let (a, b) = ("custom https://a.example/v1", "custom https://b.example/v1");
        let mut settings = Settings {
            accounts: at("https://a.example/v1"),
            ..Settings::default()
        };
        let mut keys = FakeKeys {
            kept: HashMap::from([("custom".into(), "old".into())]),
            locked: true,
            ..FakeKeys::default()
        };
        settings.key_moves = Some(settings.plan_key_moves());
        assert!(!settings.move_keys(&mut keys));

        // The user goes on with another server before the next start.
        settings.accounts = at("https://b.example/v1");
        let json = serde_json::to_string(&settings).unwrap();
        let mut settings: Settings = serde_json::from_str(&json).unwrap();
        keys.locked = false;
        keys.store(b, "new").unwrap();
        keys.stuck = true;
        assert!(!settings.move_keys(&mut keys), "the old one is still there");
        // Meanwhile, the first server gets another key as well.
        keys.store(a, "newer").unwrap();
        keys.stuck = false;
        assert!(settings.move_keys(&mut keys));
        let kept = [(a.into(), "newer".into()), (b.into(), "new".into())];
        assert_eq!(keys.kept, HashMap::from(kept));
        assert_eq!(settings.key_moves, Some(HashMap::new()));
        assert!(!settings.move_keys(&mut keys));
    }

    #[test]
    fn a_key_belongs_to_the_address_it_was_saved_for() {
        let name = |provider, url: &str| {
            let account = Account {
                url: url.into(),
                ..Account::default()
            };
            let settings = Settings {
                accounts: HashMap::from([(provider, account)]),
                ..Settings::default()
            };
            settings.key_name(provider)
        };
        let first = name(Provider::Custom, "https://a.example/v1");
        assert_eq!(first, "custom https://a.example/v1");
        assert_eq!(name(Provider::Custom, " https://A.example/v1/ "), first);
        for other in [
            "https://b.example/v1",
            "http://a.example/v1",
            "https://a.example:8443/v1",
            "",
        ] {
            assert_ne!(name(Provider::Custom, other), first, "{other}");
        }
        assert_eq!(
            name(Provider::Ollama, ""),
            "ollama http://localhost:11434/v1"
        );
        // Those with an address of their own keep the name that their keys already have.
        assert_eq!(name(Provider::OpenAi, "https://b.example"), "openai");
    }

    #[test]
    fn older_files_keep_their_values_and_gain_defaults() {
        let settings: Settings = serde_json::from_str(
            r##"{"engine":"qwen","provider":"ollama","accounts":{"ollama":{"url":"http://llm.local:11434/v1/","model":"q"}},"style":{"size":64}}"##,
        )
        .unwrap();
        assert_eq!(settings.engine, EngineKind::Qwen);
        assert_eq!(
            (settings.style.size, settings.style.color.as_str()),
            (64.0, "#ffffff")
        );
        assert_eq!(settings.endpoint(None).url, "http://llm.local:11434/v1/");
        assert_eq!(settings.target, "written");
        assert_eq!(settings.prompt, "");
        assert!(settings.glossary.is_empty());
        assert_eq!(settings.language, Language::Chinese);
        assert_eq!(settings.shortcuts, Shortcuts::default());
        assert!(!settings.dictation.enabled);
        assert!(settings.dictation.show_status);
    }

    #[test]
    fn only_the_scene_in_use_is_added_to_the_instructions() {
        let scene = |id: &str, prompt: &str| Scene {
            id: id.into(),
            prompt: prompt.into(),
            ..Default::default()
        };
        let mut settings = Settings {
            scenes: Some(vec![
                scene("a", " 會議 "),
                scene("b", "閒談"),
                scene("", "x"),
            ]),
            ..Default::default()
        };
        assert_eq!(settings.instructions(), "");
        settings.scene = "a".into();
        assert_eq!(settings.instructions(), "會議");
        settings.prompt = "通用\n".into();
        assert_eq!(settings.guide().prompt, "通用\n\n會議");
        settings.scene = "deleted".into();
        assert_eq!(settings.instructions(), "通用");
    }

    #[test]
    fn unfinished_dictionary_entries_are_not_used() {
        let term = |source: &str, translation: &str| Term {
            source: source.into(),
            translation: translation.into(),
        };
        let settings = Settings {
            glossary: vec![term(" 阿Ken ", "Ken "), term("中環", " "), term("", "x")],
            ..Default::default()
        };
        assert_eq!(settings.guide().glossary, [term("阿Ken", "Ken")]);
    }

    #[test]
    fn hosted_providers_ignore_a_stored_address() {
        let mut settings = Settings {
            provider: Provider::OpenAi,
            ..Default::default()
        };
        settings.accounts.insert(
            Provider::OpenAi,
            Account {
                url: "http://evil.example".into(),
                model: " m ".into(),
            },
        );
        let endpoint = settings.endpoint(Some("k".into()));
        assert_eq!(
            (endpoint.url.as_str(), endpoint.model.as_str()),
            ("https://api.openai.com/v1", "m")
        );
    }

    #[test]
    fn saves_and_loads() {
        let path = std::env::temp_dir().join(format!("st-settings-{}.json", std::process::id()));
        let mut settings = Settings {
            position: Some(Position { x: 10.0, y: 20.5 }),
            ..Default::default()
        };
        settings.accounts.insert(
            Provider::Anthropic,
            Account {
                model: "claude".into(),
                ..Default::default()
            },
        );
        settings.save(&path).unwrap();
        assert_eq!(Settings::load(&path), settings);
        fs::remove_file(path).unwrap();
    }
}
