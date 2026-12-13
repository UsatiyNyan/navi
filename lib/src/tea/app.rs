use super::{capabilities, effect, model, queue, sub};
use std::{collections::HashMap, rc::Rc};

pub struct App<Model: model::Model<Message>, Message> {
    model: Model,
    queue: Rc<queue::Queue<Message>>,
    capabilities: capabilities::Capabilities<Message, Model::Ext>,
    subscriptions: HashMap<Model::Sub, sub::SubscriptionHandle>,
}

pub struct AppSettings<Message, Ext> {
    pub spawner: Rc<dyn capabilities::Spawner>,
    pub emitter: capabilities::EmitterPtr<Message>,
    pub ext: capabilities::ExtPtr<Ext>,
}

impl<Model, Message: 'static> App<Model, Message>
where
    Model: model::Model<Message>,
{
    pub fn model(&self) -> &Model {
        &self.model
    }

    pub fn capabilities(&self) -> &capabilities::Capabilities<Message, Model::Ext> {
        &self.capabilities
    }

    pub fn enqueue(&self, message: Message) {
        self.queue.push(message);
    }

    pub fn new(settings: AppSettings<Message, Model::Ext>) -> Self {
        let (model, effects_init) = Model::init();
        let queue = Rc::new(queue::Queue::new());
        let capabilities =
            capabilities::Capabilities::new(settings.emitter, settings.spawner, settings.ext);
        let mut this = Self {
            model,
            queue,
            capabilities,
            subscriptions: Default::default(),
        };

        this.start_effects(effects_init);
        this.reconcile_subscriptions();

        this
    }

    pub fn run_once(&mut self) -> Option<&Model> {
        let mut effects_batch = effect::Effects::default();
        let mut is_changed = false;

        while let Some(message) = self.queue.pop() {
            let effects_once = self.model.update(message);
            effects_batch.extend(effects_once);
            is_changed = true;
        }

        self.start_effects(effects_batch);

        if is_changed {
            self.reconcile_subscriptions();
            Some(&self.model)
        } else {
            None
        }
    }

    fn start_effects(&self, effects_batch: effect::Effects<Message, Model::Ext>) {
        for effect in effects_batch {
            (effect)(&self.capabilities);
        }
    }

    fn reconcile_subscriptions(&mut self) {
        let requested_subscriptions = self.model.subscriptions();
        self.subscriptions
            .retain(|k, _| requested_subscriptions.contains(k));

        for requested_subscription in requested_subscriptions {
            match self.subscriptions.entry(requested_subscription) {
                std::collections::hash_map::Entry::Occupied(_) => {}
                std::collections::hash_map::Entry::Vacant(entry) => {
                    let subscription = Model::subscribe(entry.key(), &self.capabilities);
                    let (task, handle) = sub::abortable_subscription(subscription);
                    self.capabilities.spawn(task);
                    entry.insert(handle);
                }
            }
        }
    }
}
