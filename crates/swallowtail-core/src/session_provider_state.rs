/// Provider-owned state permitted for one interactive session.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SessionProviderStatePolicy {
    /// The session may not create durable provider-owned conversation state.
    #[default]
    Prohibited,
    /// Durable provider-owned session state survives runtime attachment close.
    DurableProviderSessionPreserved,
}

impl SessionProviderStatePolicy {}
