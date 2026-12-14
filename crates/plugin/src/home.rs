use std::sync::{Arc, OnceLock};
use std::time::Duration;

use async_trait::async_trait;
use axum::Router;
use open_home_documents::{Archive, Documents, DocumentsError, Model};
use open_home_protocol::{
    Act, Change, Document, DocumentQuery, DocumentsPage, EventReport, Failure, FailureCode,
    Handler, Hello, Kind, MetricReport, PROTOCOL, Peer, PluginId, ProtocolError, Request, Seen,
    Thing, Trace, Update, Values, ValuesReport, Watch, Welcome, method,
};
use serde_json::Value;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::Notify;

use crate::Settings;

const PATIENCE: Duration = Duration::from_secs(30);
const ACT_PATIENCE: Duration = Duration::from_secs(60);

#[derive(Debug, Error)]
pub enum StartError {
    #[error("{0} is not set. Open Home starts this program, a person does not")]
    NotInHome(&'static str),
    #[error(transparent)]
    Protocol(#[from] ProtocolError),
    #[error("the portal refused the plugin: {0}")]
    Refused(#[from] Failure),
    #[error(transparent)]
    Documents(#[from] DocumentsError),
    #[error("a socket failed: {0}")]
    Socket(#[from] std::io::Error),
}

/// What an app does for the portal.
#[async_trait]
pub trait App: Send + Sync + 'static {
    /// Does something with a thing of this app. The portal already checked access and the schema.
    async fn act(&self, act: Act) -> Result<Value, Failure>;
    /// Hears about things of others, after [`Home::watch`].
    async fn seen(&self, _seen: Seen) {}
    /// The documents changed underneath the app, because an archive was imported.
    async fn reload(&self) {}
    /// Lets go of devices before the process ends.
    async fn stop(&self) {}
}

#[derive(Default)]
struct Link {
    app: OnceLock<Arc<dyn App>>,
    model: OnceLock<(Model, Arc<BusDocuments>)>,
    stop: Notify,
}

impl Link {
    fn app(&self) -> Result<&Arc<dyn App>, Failure> {
        self.app
            .get()
            .ok_or_else(|| Failure::new(FailureCode::Unavailable, "the plugin is still starting"))
    }

    async fn import(&self, archive: Archive) -> Result<(), Failure> {
        let app = self.app()?;
        let (model, documents) = self
            .model
            .get()
            .ok_or_else(|| Failure::new(FailureCode::Invalid, "this plugin keeps no documents"))?;
        archive
            .import(documents.as_ref(), model)
            .await
            .map_err(|error| Failure::new(FailureCode::Invalid, error.to_string()))?;
        app.reload().await;
        Ok(())
    }
}

#[async_trait]
impl Handler for Link {
    async fn ask(&self, request: Request) -> Result<Value, Failure> {
        match request.method.as_str() {
            method::PING => self.app().map(|_| Value::Null),
            method::ACT => self.app()?.act(request.read()?).await,
            method::ARCHIVE_IMPORT => self.import(request.read()?).await.map(|()| Value::Null),
            method::STOP => {
                if let Some(app) = self.app.get() {
                    app.stop().await;
                }
                self.stop.notify_one();
                Ok(Value::Null)
            }
            _ => Err(request.unknown()),
        }
    }

    async fn tell(&self, request: Request) {
        if request.method == method::SEEN
            && let (Ok(seen), Some(app)) = (request.read(), self.app.get())
        {
            app.seen(seen).await;
        }
    }
}

/// The portal, as an app sees it.
#[derive(Clone)]
pub struct Home {
    peer: Peer,
    link: Arc<Link>,
}

impl std::fmt::Debug for Home {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("Home").finish_non_exhaustive()
    }
}

impl Home {
    /// Connects to the portal that started this process.
    pub async fn connect(settings: &Settings, version: &str) -> Result<Self, StartError> {
        let stream = UnixStream::connect(&settings.bus).await?;
        Self::over(stream, settings.plugin.clone(), version).await
    }

    /// Connects over any stream.
    pub async fn over(
        stream: impl AsyncRead + AsyncWrite + Send + 'static,
        plugin: PluginId,
        version: &str,
    ) -> Result<Self, StartError> {
        let link = Arc::new(Link::default());
        let peer = Peer::start(stream, link.clone());
        let hello = Hello {
            protocol: PROTOCOL,
            plugin,
            version: version.to_owned(),
        };
        let welcome: Welcome = peer.ask(method::HELLO, &hello, PATIENCE).await?;
        if welcome.protocol != PROTOCOL {
            return Err(ProtocolError::Protocol(welcome.protocol).into());
        }
        Ok(Self { peer, link })
    }

    /// The documents of this app, brought up to date with the model.
    pub async fn documents(&self, model: Model) -> Result<Arc<BusDocuments>, StartError> {
        let documents = Arc::new(BusDocuments(self.peer.clone()));
        open_home_documents::open(documents.as_ref(), &model).await?;
        let _ = self.link.model.set((model, documents.clone()));
        Ok(documents)
    }

    /// Answers the portal and shows the view until the portal says stop or goes away.
    pub async fn serve(
        self,
        settings: &Settings,
        app: Arc<dyn App>,
        view: Router,
    ) -> Result<(), StartError> {
        let _ = std::fs::remove_file(&settings.view);
        let listener = UnixListener::bind(&settings.view)?;
        self.attach(app);
        tokio::select! {
            served = async { axum::serve(listener, view).await } => served.map_err(Into::into),
            () = self.over_and_out() => Ok(()),
        }
    }

    /// Starts to answer, without a view.
    pub fn attach(&self, app: Arc<dyn App>) {
        let _ = self.link.app.set(app);
    }

    async fn over_and_out(&self) {
        tokio::select! {
            () = self.peer.closed() => {
                if let Some(app) = self.link.app.get() {
                    app.stop().await;
                }
            }
            () = self.link.stop.notified() => tokio::time::sleep(Duration::from_millis(50)).await,
        }
    }

    /// Shows a thing, or replaces what it looked like.
    pub async fn put(&self, thing: &Thing) -> Result<(), Failure> {
        self.peer.tell(method::THINGS_PUT, thing).await
    }

    pub async fn remove(&self, thing: &str) -> Result<(), Failure> {
        self.peer.tell(method::THINGS_REMOVE, &thing).await
    }

    /// Reports new values. The ones that are not named stay.
    pub async fn set(&self, thing: &str, values: Values) -> Result<(), Failure> {
        let report = ValuesReport {
            thing: thing.to_owned(),
            values,
        };
        self.peer.tell(method::PROPERTIES_SET, &report).await
    }

    pub async fn emit(&self, report: &EventReport) -> Result<(), Failure> {
        self.peer.tell(method::EVENT_EMIT, report).await
    }

    pub async fn measure(&self, name: &str, value: f64) -> Result<(), Failure> {
        let report = MetricReport {
            name: name.to_owned(),
            value,
        };
        self.peer.tell(method::METRIC, &report).await
    }

    /// Asks for things of others. The manifest has to name the word under `uses`.
    pub async fn watch(&self, is: Kind) -> Result<(), Failure> {
        let watch = Watch { is };
        self.peer.ask(method::WATCH, &watch, PATIENCE).await
    }

    /// Does something with a thing of another plugin. `cause` is what led to it, if anything did.
    pub async fn act(&self, mut act: Act, cause: Option<&Trace>) -> Result<Value, Failure> {
        act.trace = cause.cloned();
        self.peer.ask(method::ACT, &act, ACT_PATIENCE).await
    }
}

/// Documents that the portal keeps, in the database chosen for this plugin.
#[derive(Debug, Clone)]
pub struct BusDocuments(Peer);

fn failed(failure: Failure) -> DocumentsError {
    DocumentsError::Database(failure.message)
}

#[async_trait]
impl Documents for BusDocuments {
    async fn get(&self, collection: &str, key: &str) -> Result<Option<Value>, DocumentsError> {
        let query = DocumentQuery {
            collection: collection.to_owned(),
            key: key.to_owned(),
        };
        let found: Option<Document> = self
            .0
            .ask(method::DOCUMENTS_GET, &query, PATIENCE)
            .await
            .map_err(failed)?;
        Ok(found.map(|document| document.value))
    }

    async fn list(&self, collection: &str, prefix: &str) -> Result<Vec<Document>, DocumentsError> {
        let query = DocumentQuery {
            collection: collection.to_owned(),
            key: prefix.to_owned(),
        };
        self.page(Some(query)).await
    }

    async fn all(&self) -> Result<Vec<Document>, DocumentsError> {
        self.page(None).await
    }

    async fn apply(&self, changes: Vec<Change>) -> Result<(), DocumentsError> {
        self.0
            .ask(method::DOCUMENTS_APPLY, &Update { changes }, PATIENCE)
            .await
            .map_err(failed)
    }
}

impl BusDocuments {
    async fn page(&self, query: Option<DocumentQuery>) -> Result<Vec<Document>, DocumentsError> {
        let page: DocumentsPage = self
            .0
            .ask(method::DOCUMENTS_LIST, &query, PATIENCE)
            .await
            .map_err(failed)?;
        Ok(page.documents)
    }
}
