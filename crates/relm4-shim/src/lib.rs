//! The parts of Relm4 that reel's core uses (workers, channels, spawning),
//! built on tokio and flume with no GTK.
//!
//! When reel is built without its `gtk` feature, `src/lib.rs` aliases this
//! crate as `relm4`, so the upstream worker and broker files compile
//! unchanged. Only the API those files touch is here; it mirrors Relm4 0.10.

use std::fmt::{self, Debug};
use std::future::Future;
use std::marker::PhantomData;
use std::sync::LazyLock;

use tokio::runtime::Runtime;
pub use tokio::task::JoinHandle;

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("relm4-shim")
        .build()
        .expect("failed to build the shared runtime")
});

/// Spawns a [`Send`]-able future to the shared runtime.
pub fn spawn<F>(future: F) -> JoinHandle<F::Output>
where
    F: Future + Send + 'static,
    F::Output: Send + 'static,
{
    RUNTIME.spawn(future)
}

/// Relm4 runs these on the GTK main loop. There is no main loop here, so they
/// go to the shared runtime like [`spawn`].
pub fn spawn_local<F, Out>(future: F) -> JoinHandle<Out>
where
    F: Future<Output = Out> + Send + 'static,
    Out: Send + 'static,
{
    RUNTIME.spawn(future)
}

/// Spawns a blocking task in the shared runtime's thread pool.
pub fn spawn_blocking<F, R>(func: F) -> JoinHandle<R>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    RUNTIME.spawn_blocking(func)
}

/// Creates an unbounded channel.
pub fn channel<T>() -> (Sender<T>, Receiver<T>) {
    let (tx, rx) = flume::unbounded();
    (Sender(tx), Receiver(rx))
}

pub struct Sender<T>(flume::Sender<T>);

impl<T> Sender<T> {
    /// Sends a message, logging if the receiver is gone.
    pub fn emit(&self, message: T) {
        if self.0.send(message).is_err() {
            tracing::warn!("Receiver was dropped");
        }
    }

    /// Sends a message, handing it back if the receiver is gone.
    pub fn send(&self, message: T) -> Result<(), T> {
        self.0.send(message).map_err(|e| e.into_inner())
    }
}

impl<T> From<flume::Sender<T>> for Sender<T> {
    fn from(sender: flume::Sender<T>) -> Self {
        Self(sender)
    }
}

impl<T> Clone for Sender<T> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T> Debug for Sender<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Sender").field(&self.0).finish()
    }
}

pub struct Receiver<T>(flume::Receiver<T>);

impl<T> Receiver<T> {
    pub async fn recv(&self) -> Option<T> {
        self.0.recv_async().await.ok()
    }

    pub fn recv_sync(&self) -> Option<T> {
        self.0.recv().ok()
    }

    /// Forwards every message, transformed, until either side closes.
    pub async fn forward<Transformer, Output>(
        self,
        sender: impl Into<Sender<Output>>,
        transformer: Transformer,
    ) where
        Transformer: (Fn(T) -> Option<Output>) + 'static,
        Output: 'static,
    {
        let sender = sender.into();
        while let Some(message) = self.recv().await {
            if let Some(message) = transformer(message)
                && sender.send(message).is_err()
            {
                return;
            }
        }
    }
}

impl<T> Debug for Receiver<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Receiver").field(&self.0).finish()
    }
}

/// A component with no widgets that processes messages on its own thread.
pub trait Worker: Sized + Send + 'static {
    type Init: 'static + Send;
    type Input: 'static + Send + Debug;
    type Output: 'static + Send + Debug;

    fn init(init: Self::Init, sender: ComponentSender<Self>) -> Self;

    fn update(&mut self, message: Self::Input, sender: ComponentSender<Self>);

    fn builder() -> WorkerBuilder<Self> {
        WorkerBuilder(PhantomData)
    }
}

pub struct ComponentSender<W: Worker> {
    input: Sender<W::Input>,
    output: Sender<W::Output>,
}

impl<W: Worker> ComponentSender<W> {
    pub fn input_sender(&self) -> &Sender<W::Input> {
        &self.input
    }

    pub fn output_sender(&self) -> &Sender<W::Output> {
        &self.output
    }

    pub fn input(&self, message: W::Input) {
        self.input
            .send(message)
            .expect("The runtime of the component was shutdown. Maybe you accidentally dropped a controller?");
    }

    pub fn output(&self, message: W::Output) -> Result<(), W::Output> {
        self.output.send(message)
    }
}

impl<W: Worker> Clone for ComponentSender<W> {
    fn clone(&self) -> Self {
        Self {
            input: self.input.clone(),
            output: self.output.clone(),
        }
    }
}

impl<W: Worker> Debug for ComponentSender<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ComponentSender")
            .field("input", &self.input)
            .field("output", &self.output)
            .finish()
    }
}

pub struct WorkerBuilder<W: Worker>(PhantomData<W>);

impl<W: Worker> WorkerBuilder<W> {
    /// Initializes the worker on this thread, then runs its updates on a
    /// thread of its own, as Relm4 does.
    pub fn detach_worker(self, payload: W::Init) -> WorkerHandle<W> {
        let (input_sender, input_receiver) = channel::<W::Input>();
        let (output_sender, output_receiver) = channel::<W::Output>();
        let (shutdown_sender, shutdown_receiver) = flume::bounded::<()>(0);

        let sender = ComponentSender {
            input: input_sender.clone(),
            output: output_sender,
        };

        let mut state = {
            let _runtime = RUNTIME.enter();
            W::init(payload, sender.clone())
        };

        std::thread::Builder::new()
            .name(std::any::type_name::<W>().to_string())
            .spawn(move || {
                let _runtime = RUNTIME.enter();
                loop {
                    // The worker's own sender keeps the input channel open, so
                    // the loop ends when the controller drops the shutdown side.
                    let message = flume::Selector::new()
                        .recv(&input_receiver.0, |m| m.ok())
                        .recv(&shutdown_receiver, |_| None)
                        .wait();
                    match message {
                        Some(message) => state.update(message, sender.clone()),
                        None => break,
                    }
                }
            })
            .expect("failed to start worker thread");

        WorkerHandle {
            sender: input_sender,
            receiver: output_receiver,
            shutdown: shutdown_sender,
        }
    }
}

pub struct WorkerHandle<W: Worker> {
    sender: Sender<W::Input>,
    receiver: Receiver<W::Output>,
    shutdown: flume::Sender<()>,
}

impl<W: Worker> WorkerHandle<W> {
    /// Calls `func` with every output on a thread of its own.
    pub fn connect_receiver<F>(self, mut func: F) -> WorkerController<W>
    where
        F: FnMut(&mut Sender<W::Input>, W::Output) + Send + 'static,
    {
        let mut sender = self.sender.clone();
        let receiver = self.receiver;
        std::thread::spawn(move || {
            while let Some(output) = receiver.recv_sync() {
                func(&mut sender, output);
            }
        });
        WorkerController {
            sender: self.sender,
            shutdown: Some(self.shutdown),
        }
    }

    /// Sends every output, transformed, to `sender`.
    pub fn forward<X, F>(self, sender: &Sender<X>, transform: F) -> WorkerController<W>
    where
        X: Send + 'static,
        F: (Fn(W::Output) -> X) + Send + 'static,
    {
        let sender = sender.clone();
        self.connect_receiver(move |_, output| sender.emit(transform(output)))
    }

    /// Ignores the outputs.
    pub fn detach(self) -> WorkerController<W> {
        WorkerController {
            sender: self.sender,
            shutdown: Some(self.shutdown),
        }
    }
}

pub struct WorkerController<W: Worker> {
    sender: Sender<W::Input>,
    shutdown: Option<flume::Sender<()>>,
}

impl<W: Worker> WorkerController<W> {
    pub fn emit(&self, event: W::Input) {
        self.sender.emit(event);
    }

    pub const fn sender(&self) -> &Sender<W::Input> {
        &self.sender
    }

    /// Keeps the worker running after this controller is dropped.
    pub fn detach_runtime(&mut self) {
        if let Some(shutdown) = self.shutdown.take() {
            std::mem::forget(shutdown);
        }
    }
}

impl<W: Worker> Debug for WorkerController<W> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WorkerController")
            .field("sender", &self.sender)
            .finish()
    }
}
