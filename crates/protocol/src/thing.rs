use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

use crate::{ActionMeaning, Kind, Level, Meaning, ProtocolError, Schema, Tone, Values};

const ID_CHARS: usize = 128;
const TITLE_CHARS: usize = 100;
const PARTS: usize = 100;

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

fn yes() -> bool {
    true
}

fn is_yes(value: &bool) -> bool {
    *value
}

/// Reads the sizes this version knows and leaves out the others.
fn known_sizes<'de, D: Deserializer<'de>>(reader: D) -> Result<Vec<WidgetSize>, D::Error> {
    let sizes = Vec::<Value>::deserialize(reader)?;
    Ok(sizes
        .into_iter()
        .filter_map(|size| serde_json::from_value(size).ok())
        .collect())
}

/// Reads widgets and leaves out the ones that come only in sizes this version does not know.
fn usable_widgets<'de, D: Deserializer<'de>>(
    reader: D,
) -> Result<BTreeMap<String, WidgetSpec>, D::Error> {
    let mut widgets = BTreeMap::<String, WidgetSpec>::deserialize(reader)?;
    widgets.retain(|_, widget| !widget.sizes.is_empty());
    Ok(widgets)
}

/// What a thing is like at a moment. The schema sits beside the other fields, as in JSON Schema.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Property {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub means: Option<Meaning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub writable: bool,
    #[serde(default, skip_serializing_if = "is_default")]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(flatten)]
    pub schema: Schema,
}

impl Property {
    pub fn new(schema: Schema) -> Self {
        Self {
            schema,
            ..Self::default()
        }
    }

    /// Whether the thing is on.
    pub fn on_off() -> Self {
        Self::new(Schema::boolean()).means(Meaning::ON_OFF)
    }

    /// How strong the thing is, in percent. `minimum` is the lowest that is not off.
    pub fn level(minimum: f64) -> Self {
        Self::new(Schema::number(minimum, 100.0))
            .means(Meaning::LEVEL)
            .unit("%")
    }

    /// How warm the light is, in kelvins.
    pub fn color_temperature(minimum: f64, maximum: f64) -> Self {
        Self::new(Schema::number(minimum, maximum))
            .means(Meaning::COLOR_TEMPERATURE)
            .unit("K")
    }

    /// A color, as `hue` in degrees and `saturation` in percent.
    pub fn color() -> Self {
        let fields = [
            ("hue", Schema::number(0.0, 360.0)),
            ("saturation", Schema::number(0.0, 100.0)),
        ];
        Self::new(Schema::object(fields, &["hue", "saturation"])).means(Meaning::COLOR)
    }

    /// How full the battery is, in percent.
    pub fn battery() -> Self {
        Self::new(Schema::number(0.0, 100.0))
            .means(Meaning::BATTERY)
            .titled("Battery")
            .unit("%")
    }

    /// What the thing is doing, in a word or two for a person.
    pub fn status() -> Self {
        Self::new(Schema::text()).means(Meaning::STATUS)
    }

    /// How urgent the status is. The value is a [`Tone`].
    pub fn tone() -> Self {
        let tones = Tone::ALL.iter().map(|tone| tone.as_str());
        Self::new(Schema::choice(tones)).means(Meaning::TONE)
    }

    pub fn means(mut self, word: Meaning) -> Self {
        self.means = Some(word);
        self
    }

    pub fn titled(mut self, title: &str) -> Self {
        self.title = Some(title.to_owned());
        self
    }

    pub fn unit(mut self, unit: &str) -> Self {
        self.unit = Some(unit.to_owned());
        self
    }

    pub fn writable(mut self) -> Self {
        self.writable = true;
        self
    }

    /// Keeps the value from everybody. It can still be written.
    pub fn secret(mut self) -> Self {
        self.secret = true;
        self
    }

    /// Asks for another level than `control` to write it.
    pub fn needs(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// The level it takes to write it.
    pub fn level_to_write(&self) -> Level {
        self.level.unwrap_or(Level::Control)
    }
}

/// What a thing can be asked to do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct ActionSpec {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub means: Option<ActionMeaning>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<Schema>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<Level>,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub ready: bool,
}

impl ActionSpec {
    pub fn new(title: &str) -> Self {
        Self {
            title: title.to_owned(),
            means: None,
            input: None,
            level: None,
            ready: true,
        }
    }

    pub fn means(mut self, word: ActionMeaning) -> Self {
        self.means = Some(word);
        self
    }

    pub fn input(mut self, schema: Schema) -> Self {
        self.input = Some(schema);
        self
    }

    /// Whether it can be called now.
    pub fn ready(mut self, ready: bool) -> Self {
        self.ready = ready;
        self
    }

    /// Asks for another level than `control` to call it.
    pub fn needs(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    pub fn level_to_call(&self) -> Level {
        self.level.unwrap_or(Level::Control)
    }
}

/// What can happen to a thing.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct EventSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Schema>,
}

impl EventSpec {
    pub fn new(title: &str) -> Self {
        Self {
            title: Some(title.to_owned()),
            data: None,
        }
    }

    pub fn data(mut self, schema: Schema) -> Self {
        self.data = Some(schema);
        self
    }
}

/// Paths of pictures in the view of the plugin.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Picture {
    pub light: String,
    pub dark: String,
}

impl Picture {
    pub fn new(light: impl Into<String>, dark: impl Into<String>) -> Self {
        Self {
            light: light.into(),
            dark: dark.into(),
        }
    }
}

/// How much room a widget takes on a dashboard, in cells of a grid with four of them on a phone:
/// 2 × 1, 2 × 2, 4 × 2 and 4 × 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub enum WidgetSize {
    Mini,
    Small,
    Wide,
    Large,
}

/// A small page for a dashboard, beside the widgets the portal draws from properties and actions.
///
/// `view` is a path in the view of the plugin. The portal adds `config`, an object as JSON, and
/// `size` to its query. `config` describes what a person can choose, and a `default` in it is used
/// until they do. A tap opens the thing, unless the widget is `interactive` and takes it itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct WidgetSpec {
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub view: String,
    #[serde(deserialize_with = "known_sizes")]
    pub sizes: Vec<WidgetSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub config: Option<Schema>,
    #[serde(default, skip_serializing_if = "is_default")]
    pub interactive: bool,
}

impl WidgetSpec {
    /// A widget that can have each of these sizes. The first one is what a person gets at first.
    pub fn new(title: &str, view: impl Into<String>, sizes: &[WidgetSize]) -> Self {
        Self {
            title: title.to_owned(),
            description: None,
            view: view.into(),
            sizes: sizes.to_vec(),
            config: None,
            interactive: false,
        }
    }

    pub fn description(mut self, text: &str) -> Self {
        self.description = Some(text.to_owned());
        self
    }

    /// What a person can choose.
    pub fn config(mut self, schema: Schema) -> Self {
        self.config = Some(schema);
        self
    }

    /// Takes taps itself instead of opening the thing.
    pub fn interactive(mut self) -> Self {
        self.interactive = true;
        self
    }
}

/// Something a plugin brings into the home. It describes itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[non_exhaustive]
pub struct Thing {
    pub id: String,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub is: Vec<Kind>,
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub properties: BTreeMap<String, Property>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub actions: BTreeMap<String, ActionSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub events: BTreeMap<String, EventSpec>,
    #[serde(
        default,
        deserialize_with = "usable_widgets",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub widgets: BTreeMap<String, WidgetSpec>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: Values,
}

impl Thing {
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            area: None,
            is: Vec::new(),
            available: true,
            picture: None,
            view: None,
            properties: BTreeMap::new(),
            actions: BTreeMap::new(),
            events: BTreeMap::new(),
            widgets: BTreeMap::new(),
            values: Values::new(),
        }
    }

    /// Where in the home it is.
    pub fn area(mut self, area: impl Into<String>) -> Self {
        self.area = Some(area.into());
        self
    }

    /// Adds a kind. The first one is the main one.
    pub fn is(mut self, kind: Kind) -> Self {
        self.is.push(kind);
        self
    }

    pub fn available(mut self, available: bool) -> Self {
        self.available = available;
        self
    }

    pub fn picture(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }

    /// The page of the thing, a path in the view of the plugin.
    pub fn view(mut self, path: impl Into<String>) -> Self {
        self.view = Some(path.into());
        self
    }

    /// Adds a property with its value now.
    pub fn property(mut self, name: &str, property: Property, value: impl Into<Value>) -> Self {
        self.properties.insert(name.to_owned(), property);
        self.values.insert(name.to_owned(), value.into());
        self
    }

    pub fn action(mut self, name: &str, action: ActionSpec) -> Self {
        self.actions.insert(name.to_owned(), action);
        self
    }

    pub fn event(mut self, name: &str, event: EventSpec) -> Self {
        self.events.insert(name.to_owned(), event);
        self
    }

    pub fn widget(mut self, name: &str, widget: WidgetSpec) -> Self {
        self.widgets.insert(name.to_owned(), widget);
        self
    }

    /// Refuses a thing that could not be shown or named safely.
    pub fn check(&self) -> Result<(), ProtocolError> {
        let name_fits = |name: &str| {
            (1..=ID_CHARS).contains(&name.len())
                && name
                    .chars()
                    .all(|one| one.is_ascii_alphanumeric() || "-_.:".contains(one))
        };
        let is_path = |path: &str| {
            path.starts_with('/')
                && !path.starts_with("//")
                && !path.contains("..")
                && !path.contains(['\\', '\n', '\r'])
        };
        let parts =
            self.properties.len() + self.actions.len() + self.events.len() + self.widgets.len();
        let mut names = self
            .properties
            .keys()
            .chain(self.actions.keys())
            .chain(self.events.keys())
            .chain(self.widgets.keys());
        let pictures = self.picture.iter().flat_map(|one| [&one.light, &one.dark]);
        let pages = self.widgets.values().map(|one| &one.view);
        let reason = if !name_fits(&self.id) {
            "its id takes letters, digits and - _ . :"
        } else if self.title.is_empty() || self.title.chars().count() > TITLE_CHARS {
            "its title takes 1 to 100 characters"
        } else if parts > PARTS {
            "it has more than 100 parts"
        } else if !names.all(|name| name_fits(name)) {
            "a name of a part takes letters, digits and - _ . :"
        } else if !pictures
            .chain(&self.view)
            .chain(pages)
            .all(|path| is_path(path))
        {
            "a path has to start with / and stay in the view"
        } else if self.widgets.values().any(|one| one.sizes.is_empty()) {
            "a widget needs at least one size"
        } else {
            return Ok(());
        };
        Err(ProtocolError::Thing {
            thing: self.id.chars().take(ID_CHARS).collect(),
            reason: reason.to_owned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_thing_nobody_planned_for_is_read_and_written_back() {
        let text = json!({
            "id": "pond-1",
            "title": "Pond",
            "is": ["koi-pond"],
            "properties": {
                "mood": { "type": "string", "enum": ["calm", "hungry"], "x-ripples": 3 }
            },
            "actions": { "feed": { "title": "Feed", "input": { "type": "number" } } }
        });
        let thing: Thing = serde_json::from_value(text.clone()).expect("thing");
        thing.check().expect("usable");
        assert_eq!(serde_json::to_value(&thing).expect("json"), text);
    }

    #[test]
    fn a_path_out_of_the_view_is_refused() {
        for path in [
            "//evil.example/x",
            "/../../api/people",
            "https://evil.example",
        ] {
            let thing = Thing {
                view: Some(path.to_owned()),
                ..Thing::new("a", "A")
            };
            assert!(thing.check().is_err(), "{path}");
            let widget = WidgetSpec::new("A", path, &[WidgetSize::Small]);
            let thing = Thing {
                widgets: [("a".to_owned(), widget)].into(),
                ..Thing::new("a", "A")
            };
            assert!(thing.check().is_err(), "{path}");
        }
    }

    #[test]
    fn a_size_from_the_future_does_not_hide_the_thing() {
        let thing: Thing = serde_json::from_value(json!({
            "id": "a",
            "title": "A",
            "widgets": {
                "map": { "title": "Map", "view": "/map", "sizes": ["huge", "wide"] },
                "wall": { "title": "Wall", "view": "/wall", "sizes": ["huge"] }
            }
        }))
        .expect("thing");
        thing.check().expect("usable");
        assert_eq!(thing.widgets["map"].sizes, [WidgetSize::Wide]);
        assert!(!thing.widgets.contains_key("wall"));
    }

    #[test]
    fn a_ready_made_property_fits_its_meaning() {
        for property in [
            Property::on_off(),
            Property::level(1.0),
            Property::color_temperature(2000.0, 6500.0),
            Property::color(),
            Property::battery(),
            Property::status(),
            Property::tone(),
        ] {
            let meaning = property.means.as_ref().expect("meaning");
            assert!(meaning.fits(&property.schema), "{meaning}");
        }
        assert!(!Meaning::COLOR.fits(&Schema::text()));
        assert!(Meaning::custom("hue.effect").fits(&Schema::text()));
    }

    #[test]
    fn a_widget_needs_a_size() {
        let with = |sizes: &[WidgetSize]| Thing {
            widgets: [("map".to_owned(), WidgetSpec::new("Map", "/?map", sizes))].into(),
            ..Thing::new("a", "A")
        };
        assert!(with(&[WidgetSize::Wide]).check().is_ok());
        assert!(with(&[]).check().is_err());
    }
}
