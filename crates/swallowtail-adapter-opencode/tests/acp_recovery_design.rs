// Test-only model of the proposed Contract 042 admission and evidence gates.
// It exercises synthetic custody and producer signals without changing ACP runtime support.

use futures_executor::block_on;
use swallowtail_adapter_opencode::{opencode_acp_binding, opencode_acp_claim};
use swallowtail_core::{ExecutionHostId, InterfaceCompatibilityAssessment};
use swallowtail_runtime::{
    CheckedProcessRef, EnvironmentRef, ProcessRequest, ProviderRecoveryPolicy, ScopeId,
    WorkingResourceRef,
};

use super::{FixtureHost, Scenario, target};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Recovery {
    GitLabGateway,
    Overflow,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Binding {
    version: &'static str,
    recovery: Recovery,
    launch: ProcessRequest,
    configuration_revision: u64,
    effective_model: &'static str,
    summary_model: Option<&'static str>,
    auto_compaction: bool,
    other_retries_disabled: bool,
}

impl Binding {
    fn fixture(version: &'static str, recovery: Recovery) -> Self {
        let model = match recovery {
            Recovery::GitLabGateway => "gitlab/duo-chat-haiku-5-5",
            Recovery::Overflow => "fixture/compatible-model",
        };
        Self {
            version,
            recovery,
            launch: ProcessRequest::new(target().executable().clone())
                .with_arguments(["acp".to_owned(), "--pure".to_owned()])
                .with_environment([
                    EnvironmentRef::new("fixture.recovery.environment").expect("environment")
                ])
                .with_working_resource(
                    WorkingResourceRef::new("fixture.recovery.workspace").expect("resource"),
                ),
            configuration_revision: 1,
            effective_model: model,
            summary_model: (recovery == Recovery::Overflow).then_some(model),
            auto_compaction: recovery == Recovery::Overflow,
            other_retries_disabled: true,
        }
    }

    fn selected_candidate(&self) -> bool {
        self.other_retries_disabled
            && match (self.version, self.recovery) {
                ("1.19.5" | "1.19.6", Recovery::GitLabGateway) => {
                    self.effective_model == "gitlab/duo-chat-haiku-5-5"
                        && self.summary_model.is_none()
                        && !self.auto_compaction
                }
                ("1.19.6", Recovery::Overflow) => {
                    self.effective_model == "fixture/compatible-model"
                        && self.summary_model == Some(self.effective_model)
                        && self.auto_compaction
                }
                _ => false,
            }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Effect {
    ResolveResource,
    Spawn,
    HarnessLogin,
    Prompt,
    GatewayResend,
    Summary,
    ResumePrompt,
    Fence,
    CancelSameSession,
    Close,
    Join,
    Release,
}

#[derive(Default)]
struct FakeHost {
    current_binding: Option<Binding>,
    effects: Vec<Effect>,
}

impl FakeHost {
    /// One fake commit point. Production must hold equivalent host custody
    /// across resource acquisition and checked start.
    fn open(
        &mut self,
        expected: &Binding,
        policy: ProviderRecoveryPolicy,
        selected: Option<Recovery>,
    ) -> Result<Turn<'_>, ()> {
        if policy != ProviderRecoveryPolicy::ManagedAllowed
            || selected != Some(expected.recovery)
            || !expected.selected_candidate()
            || self.current_binding.as_ref() != Some(expected)
        {
            return Err(());
        }
        self.effects.extend([
            Effect::ResolveResource,
            Effect::Spawn,
            Effect::HarnessLogin,
            Effect::Prompt,
        ]);
        Ok(Turn {
            recovery: expected.recovery,
            next: 1,
            stage: Stage::Initial,
            cancel_requested: false,
            terminal: None,
            effects: &mut self.effects,
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Stage {
    Initial,
    GatewayResent,
    SummaryStarted,
    SummaryFinished,
    Continued,
    Answer,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Signal {
    Gateway401BeforeContent,
    StartOverflowSummary,
    SummaryUsage,
    SummaryFinished,
    Continue,
    Answer,
    EndTurn,
    NativeFailure,
    Refusal,
    Cancelled,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Terminal {
    Completed,
    NativeFailure,
    Refusal,
    Cancelled,
    EvidenceRejected,
}

struct Turn<'a> {
    recovery: Recovery,
    next: usize,
    stage: Stage,
    cancel_requested: bool,
    terminal: Option<Terminal>,
    effects: &'a mut Vec<Effect>,
}

impl Turn<'_> {
    fn request_cancel(&mut self) {
        if !self.cancel_requested && self.terminal.is_none() {
            self.cancel_requested = true;
            self.effects
                .extend([Effect::Fence, Effect::CancelSameSession]);
        }
    }

    // The fake harness checks recovery intents itself before recording a model
    // effect. Nothing here sends a Swallowtail retry or a second ACP prompt.
    fn on_harness_signal(&mut self, session: &str, prompt: &str, sequence: usize, signal: Signal) {
        if self.terminal.is_some() {
            return;
        }
        if (session, prompt, sequence) != ("fixture-session", "fixture-prompt", self.next) {
            self.settle(Terminal::EvidenceRejected);
            return;
        }
        self.next += 1;
        if self.cancel_requested && !matches!(signal, Signal::Cancelled | Signal::NativeFailure) {
            return;
        }
        match (self.recovery, self.stage, signal) {
            (Recovery::GitLabGateway, Stage::Initial, Signal::Gateway401BeforeContent) => {
                self.stage = Stage::GatewayResent;
                self.effects.push(Effect::GatewayResend);
            }
            (Recovery::Overflow, Stage::Initial, Signal::StartOverflowSummary) => {
                self.stage = Stage::SummaryStarted;
                self.effects.push(Effect::Summary);
            }
            (Recovery::Overflow, Stage::SummaryStarted, Signal::SummaryUsage) => {}
            (Recovery::Overflow, Stage::SummaryStarted, Signal::SummaryFinished) => {
                self.stage = Stage::SummaryFinished;
            }
            (Recovery::Overflow, Stage::SummaryFinished, Signal::Continue) => {
                self.stage = Stage::Continued;
                self.effects.push(Effect::ResumePrompt);
            }
            (_, Stage::Initial | Stage::GatewayResent | Stage::Continued, Signal::Answer) => {
                self.stage = Stage::Answer;
            }
            (_, Stage::Answer, Signal::EndTurn) => self.settle(Terminal::Completed),
            (_, _, Signal::NativeFailure) => self.settle(Terminal::NativeFailure),
            (_, _, Signal::Refusal) => self.settle(Terminal::Refusal),
            (_, _, Signal::Cancelled) => self.settle(Terminal::Cancelled),
            _ => self.settle(Terminal::EvidenceRejected),
        }
    }

    fn settle(&mut self, terminal: Terminal) {
        self.terminal = Some(terminal);
        if !self.cancel_requested {
            self.effects.push(Effect::Fence);
            if terminal == Terminal::EvidenceRejected {
                self.effects.push(Effect::CancelSameSession);
            }
        }
        self.effects
            .extend([Effect::Close, Effect::Join, Effect::Release]);
    }
}

#[test]
fn fake_checked_admission_requires_exact_opt_in_and_current_configuration() {
    let gateway = Binding::fixture("1.19.5", Recovery::GitLabGateway);
    let overflow = Binding::fixture("1.19.6", Recovery::Overflow);
    let managed = ProviderRecoveryPolicy::ManagedAllowed;
    let mut host = FakeHost {
        current_binding: Some(gateway.clone()),
        ..FakeHost::default()
    };
    for (binding, policy, requested) in [
        (
            &gateway,
            ProviderRecoveryPolicy::default(),
            Some(Recovery::GitLabGateway),
        ),
        (&gateway, managed, None),
        (&gateway, managed, Some(Recovery::Overflow)),
        (&overflow, managed, Some(Recovery::Overflow)),
    ] {
        assert!(host.open(binding, policy, requested).is_err());
        assert!(host.effects.is_empty());
    }

    for current in [
        Some(Binding {
            configuration_revision: 2,
            ..gateway.clone()
        }),
        Some(Binding {
            launch: gateway
                .launch
                .clone()
                .with_environment([
                    EnvironmentRef::new("fixture.other.environment").expect("environment")
                ]),
            ..gateway.clone()
        }),
        None,
    ] {
        host.current_binding = current;
        assert!(
            host.open(&gateway, managed, Some(gateway.recovery))
                .is_err()
        );
        assert!(host.effects.is_empty());
    }

    for invalid in [
        Binding {
            effective_model: "fixture/fallback",
            ..gateway.clone()
        },
        Binding {
            auto_compaction: true,
            ..gateway.clone()
        },
        Binding {
            other_retries_disabled: false,
            ..gateway.clone()
        },
        Binding {
            summary_model: Some("fixture/other"),
            ..overflow.clone()
        },
        Binding::fixture("1.19.5", Recovery::Overflow),
        Binding::fixture("1.19.4", Recovery::GitLabGateway),
        Binding::fixture("1.19.7", Recovery::GitLabGateway),
    ] {
        host.current_binding = Some(invalid.clone());
        assert!(
            host.open(&invalid, managed, Some(invalid.recovery))
                .is_err()
        );
        assert!(host.effects.is_empty());
    }
}

#[test]
fn stock_process_service_cannot_supply_checked_recovery_admission() {
    let host = FixtureHost::new(Scenario::Success);
    let services = host.services(ExecutionHostId::new("fixture.recovery.host").expect("host"));
    let process = services.process().expect("stock process service");
    let binding = CheckedProcessRef::new("fixture.recovery.binding").expect("binding");
    let request = Binding::fixture("1.19.6", Recovery::Overflow).launch;
    let scope = ScopeId::new("fixture.recovery.scope").expect("scope");
    assert!(
        block_on(process.validate_checked(scope.clone(), binding.clone(), request.clone()))
            .is_err()
    );
    assert!(block_on(process.start_checked(scope, binding, request)).is_err());
    assert!(!host.process_started());
}

#[test]
fn fake_gateway_admission_bounds_one_retry_before_content_on_each_version() {
    use Signal::{Answer, EndTurn, Gateway401BeforeContent, Refusal, StartOverflowSummary};

    for version in ["1.19.5", "1.19.6"] {
        let binding = Binding::fixture(version, Recovery::GitLabGateway);
        for (signals, terminal, extra_effects) in [
            (
                &[Gateway401BeforeContent, Answer, EndTurn][..],
                Terminal::Completed,
                &[Effect::GatewayResend][..],
            ),
            (
                &[Gateway401BeforeContent; 2][..],
                Terminal::EvidenceRejected,
                &[Effect::GatewayResend][..],
            ),
            (
                &[Answer, Gateway401BeforeContent][..],
                Terminal::EvidenceRejected,
                &[][..],
            ),
            (
                &[StartOverflowSummary][..],
                Terminal::EvidenceRejected,
                &[][..],
            ),
            (&[Refusal][..], Terminal::Refusal, &[][..]),
        ] {
            assert_settlement(&binding, signals, terminal, extra_effects);
        }
    }
}

#[test]
fn fake_overflow_admission_requires_summary_then_one_continuation_and_answer() {
    use Signal::{
        Answer, Continue, EndTurn, NativeFailure, StartOverflowSummary, SummaryFinished,
        SummaryUsage,
    };

    let binding = Binding::fixture("1.19.6", Recovery::Overflow);
    for (tail, terminal, extra_effects) in [
        (
            &[SummaryFinished, Continue, Answer, EndTurn][..],
            Terminal::Completed,
            &[Effect::ResumePrompt][..],
        ),
        (&[NativeFailure][..], Terminal::NativeFailure, &[][..]),
        (&[EndTurn][..], Terminal::EvidenceRejected, &[][..]),
        (
            &[SummaryFinished, Continue, StartOverflowSummary][..],
            Terminal::EvidenceRejected,
            &[Effect::ResumePrompt][..],
        ),
    ] {
        let mut signals = vec![StartOverflowSummary, SummaryUsage];
        signals.extend_from_slice(tail);
        let mut expected = vec![Effect::Summary];
        expected.extend_from_slice(extra_effects);
        assert_settlement(&binding, &signals, terminal, &expected);
    }
}

fn assert_settlement(
    binding: &Binding,
    signals: &[Signal],
    terminal: Terminal,
    extra_effects: &[Effect],
) {
    let mut host = FakeHost {
        current_binding: Some(binding.clone()),
        ..FakeHost::default()
    };
    let mut turn = host
        .open(
            binding,
            ProviderRecoveryPolicy::ManagedAllowed,
            Some(binding.recovery),
        )
        .expect("exact fake profile admits");
    for (index, signal) in signals.iter().copied().enumerate() {
        turn.on_harness_signal("fixture-session", "fixture-prompt", index + 1, signal);
    }
    assert_eq!(turn.terminal, Some(terminal), "{signals:?}");

    let mut expected = vec![
        Effect::ResolveResource,
        Effect::Spawn,
        Effect::HarnessLogin,
        Effect::Prompt,
    ];
    expected.extend_from_slice(extra_effects);
    expected.push(Effect::Fence);
    if terminal == Terminal::EvidenceRejected {
        expected.push(Effect::CancelSameSession);
    }
    expected.extend([Effect::Close, Effect::Join, Effect::Release]);
    assert_eq!(host.effects, expected, "{signals:?}");
}

#[test]
fn fake_same_session_cancellation_fences_continuation_then_joins() {
    use Signal::{Cancelled, Continue, StartOverflowSummary, SummaryFinished};

    let binding = Binding::fixture("1.19.6", Recovery::Overflow);
    let mut host = FakeHost {
        current_binding: Some(binding.clone()),
        ..FakeHost::default()
    };
    let mut turn = host
        .open(
            &binding,
            ProviderRecoveryPolicy::ManagedAllowed,
            Some(Recovery::Overflow),
        )
        .expect("exact fake profile admits");
    turn.on_harness_signal("fixture-session", "fixture-prompt", 1, StartOverflowSummary);
    turn.on_harness_signal("fixture-session", "fixture-prompt", 2, SummaryFinished);
    turn.request_cancel();
    turn.on_harness_signal("fixture-session", "fixture-prompt", 3, Continue);
    assert_eq!(turn.terminal, None);
    turn.on_harness_signal("fixture-session", "fixture-prompt", 4, Cancelled);
    assert_eq!(turn.terminal, Some(Terminal::Cancelled));
    assert_eq!(
        &host.effects[4..],
        [
            Effect::Summary,
            Effect::Fence,
            Effect::CancelSameSession,
            Effect::Close,
            Effect::Join,
            Effect::Release
        ],
    );
}

#[test]
fn fake_typed_evidence_refuses_foreign_or_out_of_order_recovery_before_extra_effects() {
    for (session, prompt, sequence) in [
        ("foreign-session", "fixture-prompt", 1),
        ("fixture-session", "foreign-prompt", 1),
        ("fixture-session", "fixture-prompt", 2),
    ] {
        let binding = Binding::fixture("1.19.6", Recovery::Overflow);
        let mut host = FakeHost {
            current_binding: Some(binding.clone()),
            ..FakeHost::default()
        };
        let mut turn = host
            .open(
                &binding,
                ProviderRecoveryPolicy::ManagedAllowed,
                Some(binding.recovery),
            )
            .expect("exact fake profile admits");
        turn.on_harness_signal(session, prompt, sequence, Signal::StartOverflowSummary);
        assert_eq!(turn.terminal, Some(Terminal::EvidenceRejected));
        assert_eq!(
            &host.effects[4..],
            [
                Effect::Fence,
                Effect::CancelSameSession,
                Effect::Close,
                Effect::Join,
                Effect::Release
            ],
        );
    }
}

#[test]
fn design_proof_leaves_exact_production_claim_unchanged() {
    let claim = opencode_acp_claim();
    let assess = |version| claim.assess(opencode_acp_binding(version).expect("binding").version());
    assert!(matches!(
        assess("1.19.4"),
        InterfaceCompatibilityAssessment::Qualified(_)
    ));
    assert!(matches!(
        assess("1.18.36"),
        InterfaceCompatibilityAssessment::Incompatible
    ));
    for version in ["1.19.5", "1.19.6"] {
        assert!(matches!(
            assess(version),
            InterfaceCompatibilityAssessment::UnverifiedNewer(_)
        ));
    }
}
