//! The smallest plugin with something to see: two lamps that exist only here.

use std::sync::Arc;

use async_trait::async_trait;
use open_home_plugin::documents::{Documents, Model};
use open_home_plugin::protocol::{
    Act, Action, Failure, FailureCode, Kind, Property, Schema, Thing,
};
use open_home_plugin::{App, BusDocuments, Home, Settings, StartError, view};
use serde_json::{Value, json};

const MODEL: Model = Model {
    app: "lamps",
    version: env!("CARGO_PKG_VERSION"),
    steps: &[],
};
const LAMPS: [(&str, &str, &str); 2] = [
    ("desk", "Desk lamp", "Study"),
    ("ceiling", "Ceiling", "Kitchen"),
];

struct Lamps {
    home: Home,
    documents: Arc<BusDocuments>,
}

impl Lamps {
    async fn show(&self, id: &str, title: &str, area: &str) -> Result<(), Failure> {
        let mut lamp = Thing::new(id, title).area(area).is(Kind::LIGHT);
        let effects = Schema::choice(["none", "candle", "fire"]);
        let defaults = [
            ("on", json!(false), Property::on_off()),
            ("brightness", json!(60), Property::level(1.0)),
            (
                "warmth",
                json!(2700),
                Property::color_temperature(2000.0, 6500.0),
            ),
            (
                "color",
                json!({ "hue": 40, "saturation": 70 }),
                Property::color(),
            ),
            (
                "effect",
                json!("none"),
                Property::new(effects).titled("Effect"),
            ),
        ];
        for (name, default, property) in defaults {
            let kept = self.documents.get("lamps", &format!("{id}:{name}")).await;
            let value = kept.map_err(Failure::failed)?.unwrap_or(default);
            lamp = lamp.property(name, property.writable(), value);
        }
        self.home.put(&lamp).await
    }

    async fn show_all(&self) -> Result<(), Failure> {
        for (id, title, area) in LAMPS {
            self.show(id, title, area).await?;
        }
        Ok(())
    }
}

#[async_trait]
impl App for Lamps {
    async fn act(&self, act: Act) -> Result<Value, Failure> {
        let Action::Write { property, value } = act.action else {
            return Err(Failure::new(FailureCode::NotFound, "a lamp has no actions"));
        };
        let key = format!("{}:{property}", act.thing);
        let kept = self.documents.put("lamps", &key, value.clone()).await;
        kept.map_err(Failure::failed)?;
        let values = [(property, value)].into();
        self.home.set(&act.thing, values).await?;
        Ok(Value::Null)
    }

    async fn reload(&self) {
        if let Err(error) = self.show_all().await {
            tracing::warn!(%error, "the lamps were not shown again");
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), StartError> {
    open_home_plugin::start_log();
    let settings = Settings::from_env()?;
    let home = Home::connect(&settings, env!("CARGO_PKG_VERSION")).await?;
    let lamps = Arc::new(Lamps {
        documents: home.documents(MODEL).await?,
        home: home.clone(),
    });
    lamps.show_all().await?;
    tracing::info!("two lamps are ready");
    home.serve(&settings, lamps, view::files("web")).await
}
