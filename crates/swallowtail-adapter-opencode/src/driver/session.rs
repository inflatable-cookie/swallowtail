struct OpenCodeSessionHandle {
    request_id: RequestId,
    runtime_id: RuntimeSessionId,
    resume_binding: SessionResumeBinding,
    provider_id: ProviderId,
    model_id: swallowtail_core::ModelId,
    provider_session_id: String,
    event_protocol: EventProtocol,
    directory: String,
    endpoint: String,
    services: HostServices,
    transport: CurlTransport,
    access: Option<AccessLeases>,
    active: ActiveSlot,
    cancellation: Arc<SessionCancellation>,
    reasoning_mode: Option<swallowtail_core::ReasoningMode>,
    structured_output: Option<StructuredOutputDescriptor>,
    image_attachments: bool,
    provider_callbacks: bool,
    active_turn_detachment: bool,
    callback_run_id: Option<swallowtail_runtime::RuntimeRunId>,
}

impl InteractiveSessionHandle for OpenCodeSessionHandle {
    fn request_id(&self) -> &RequestId {
        &self.request_id
    }

    fn session_id(&self) -> &RuntimeSessionId {
        &self.runtime_id
    }

    fn provider_session_ref(&self) -> Option<&SessionRef> {
        Some(self.resume_binding.provider_session_ref())
    }

    fn resume_binding(&self) -> Option<&SessionResumeBinding> {
        Some(&self.resume_binding)
    }

    fn start_turn<'a>(
        &'a mut self,
        request: TurnRequest,
        services: HostServices,
    ) -> BoxFuture<'a, Result<Box<dyn TurnHandle>, RuntimeFailure>> {
        Box::pin(async move {
            services.require_execution_host(self.resume_binding.execution_host_id())?;
            validate_turn(&request, &services, self.image_attachments)?;
            let turn_scope = scope("turn", request.turn_id().as_str())?;
            if self.cancellation.requested.load(Ordering::SeqCst) {
                return Err(session_cancelled());
            }
            reap_finished(&self.active).await?;
            if self
                .active
                .lock()
                .expect("active turn lock poisoned")
                .is_some()
            {
                return Err(failure(
                    "swallowtail.opencode.turn_active",
                    "OpenCode session already has an active turn",
                ));
            }
            let (event_sender, event_stream) = runtime_event_channel(EVENT_CAPACITY)?;
            let events_dropped = Arc::new(AtomicBool::new(false));
            let event_stream = ObservedEventStream {
                inner: event_stream,
                dropped: Arc::clone(&events_dropped),
            };
            let (terminal_sender, terminal) = terminal_outcome_channel();
            let terminal_flag = Arc::new(AtomicBool::new(false));
            let (file, attachment) = input::prepare(
                request.attachments().next().cloned(),
                &services,
                turn_scope.clone(),
            )
            .await?;
            let prompt_request = match prompt(
                &self.provider_session_id,
                self.provider_id.as_str(),
                self.model_id.as_str(),
                &self.directory,
                PromptPayload {
                    content: request.content().as_str(),
                    reasoning: self.reasoning_mode.as_ref(),
                    structured_output: self.structured_output.as_ref(),
                    file: file.as_ref(),
                },
            ) {
                Ok(request) => request,
                Err(error) => {
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            let stream_cancelled = Arc::new(AtomicBool::new(false));
            let subscription = match self
                .transport
                .subscribe(
                    turn_scope.clone(),
                    self.endpoint.clone(),
                    self.directory.clone(),
                    &services,
                    Arc::clone(&stream_cancelled),
                )
                .await
            {
                Ok(subscription) => subscription,
                Err(error) => {
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            if let Err(error) =
                event_sender.send(RuntimeEvent::new(1, RuntimeEventKind::Started))
            {
                // Signal the SSE worker to stop before joining it so the
                // blocking fetch exits promptly instead of stalling close.
                stream_cancelled.store(true, Ordering::SeqCst);
                let _ = subscription.close().await;
                let _ = attachment.release().await;
                return Err(error);
            }
            let (callback_hub, callback_exchange) = if self.provider_callbacks {
                let (hub, exchange) = callback::CallbackHub::new(
                    turn_scope.clone(),
                    self.directory.clone(),
                    self.endpoint.clone(),
                    services.clone(),
                    self.transport.clone(),
                    Arc::clone(&stream_cancelled),
                );
                (Some(hub), Some(exchange))
            } else {
                (None, None)
            };
            let detachment_stream = Arc::clone(&stream_cancelled);
            let cancellation = Arc::new(TurnCancellation {
                scope: turn_scope.clone(),
                session_id: self.provider_session_id.clone(),
                directory: self.directory.clone(),
                endpoint: self.endpoint.clone(),
                services: services.clone(),
                transport: self.transport.clone(),
                stream_cancelled: Arc::clone(&stream_cancelled),
                requested: AtomicBool::new(false),
                callbacks: callback_hub.clone(),
            });
            let detachment = self.active_turn_detachment.then(|| {
                Arc::new(TurnDetachment {
                    stream_cancelled: detachment_stream,
                    terminal: Arc::clone(&terminal_flag),
                    cancellation: Arc::clone(&cancellation),
                    requested: AtomicBool::new(false),
                })
            });
            let task_service = services.task().cloned().expect("validated task service");
            let pump_cancellation = Arc::clone(&cancellation);
            let pump_terminal = Arc::clone(&terminal_flag);
            let deadline = request.deadline();
            let turn_id = request.turn_id().clone();
            let pump_turn_id = turn_id.clone();
            let callback_operation = self.callback_run_id.clone().map_or_else(
                || swallowtail_runtime::CallbackOperationId::Turn(turn_id.clone()),
                swallowtail_runtime::CallbackOperationId::Run,
            );
            let pump_services = services.clone();
            let pump_callback_hub = callback_hub.clone();
            let event_protocol = self.event_protocol;
            let pump_detachment = detachment.clone();
            // The pump takes the subscription from this slot only when it runs.
            // If the spawn is refused the slot still holds it, so the failure
            // path can close the SSE worker instead of detaching it.
            let subscription_slot = Arc::new(Mutex::new(Some(subscription)));
            let pump_subscription_slot = Arc::clone(&subscription_slot);
            let task = match task_service.spawn(
                turn_scope.clone(),
                Box::pin(async move {
                    let Some(subscription) = pump_subscription_slot
                        .lock()
                        .expect("OpenCode subscription slot lock poisoned")
                        .take()
                    else {
                        return;
                    };
                    pump_turn(TurnPump {
                        turn_id: pump_turn_id,
                        event_protocol,
                        subscription,
                        deadline,
                        services: pump_services,
                        cancellation: pump_cancellation,
                        detachment: pump_detachment,
                        events: event_sender,
                        events_dropped,
                        terminal: terminal_sender,
                        terminal_flag: Arc::clone(&pump_terminal),
                        callback_hub: pump_callback_hub,
                        callback_operation,
                    })
                    .await;
                }),
            ) {
                Ok(task) => task,
                Err(error) => {
                    // Stop the SSE worker before returning: dropping the
                    // subscription alone leaves its blocking fetch running.
                    stream_cancelled.store(true, Ordering::SeqCst);
                    let unspawned = subscription_slot
                        .lock()
                        .expect("OpenCode subscription slot lock poisoned")
                        .take();
                    if let Some(subscription) = unspawned {
                        let _ = subscription.close().await;
                    }
                    if let Some(callback_hub) = callback_hub {
                        callback_hub.abandon(swallowtail_runtime::CallbackAbandonment::Closed);
                    }
                    let _ = attachment.release().await;
                    return Err(error);
                }
            };
            let prompt_cancelled = Arc::new(AtomicBool::new(false));
            let prompt_response = complete_before_deadline(
                self.transport.request(
                    turn_scope.clone(),
                    self.endpoint.clone(),
                    prompt_request,
                    &services,
                    Arc::clone(&prompt_cancelled),
                ),
                deadline,
                &services,
                prompt_cancelled,
                "swallowtail.opencode.prompt_timed_out",
                "OpenCode prompt submission timed out",
            )
            .await;
            let prompt_result = match prompt_response {
                Ok(response) => require_no_content(&response),
                Err(error) => Err(error),
            };
            let mut task = Some(task);
            let start_result = prompt_result.and_then(|()| {
                let mut active = self.active.lock().expect("active turn lock poisoned");
                // Session cancellation records its request before inspecting this slot.
                if self.cancellation.requested.load(Ordering::SeqCst) {
                    return Err(session_cancelled());
                }
                *active = Some(ActiveTurn {
                    task: task.take(),
                    cancellation: Arc::clone(&cancellation),
                    detachment: detachment.clone(),
                    terminal: Arc::clone(&terminal_flag),
                    attachment: attachment.clone(),
                });
                Ok(())
            });
            if let Err(error) = start_result {
                let _ = cancellation.request_bounded().await;
                if let Some(task) = task {
                    let _ = task.join().await;
                }
                let _ = attachment.release().await;
                return Err(error);
            }
            Ok(Box::new(OpenCodeTurnHandle {
                runtime_id: turn_id,
                events: Some(Box::pin(event_stream)),
                terminal: Some(Box::pin(terminal)),
                cancellation,
                detachment,
                terminal_flag,
                active: Arc::clone(&self.active),
                callbacks: callback_exchange,
                attachment,
            }) as Box<dyn TurnHandle>)
        })
    }

    fn cancellation(&self) -> &dyn CancellationControl {
        self.cancellation.as_ref()
    }

    fn close(
        mut self: Box<Self>,
        request: swallowtail_runtime::SessionCleanupRequest,
        services: HostServices,
    ) -> BoxFuture<'static, CleanupOutcome> {
        let execution_host_id = self.resume_binding.execution_host_id().clone();
        swallowtail_runtime::bound_session_cleanup(
            execution_host_id,
            request,
            services,
            Box::pin(async move {
            let active_cleanup = close_active(&self.active).await;
            let lease_cleanup = match self.access.as_mut() {
                Some(access) => access.release(&self.services).await,
                None => CleanupOutcome::NotApplicable,
            };
                CleanupOutcome::merge(active_cleanup, lease_cleanup)
            }),
        )
    }
}

fn session_cancelled() -> RuntimeFailure {
    failure(
        "swallowtail.opencode.session_cancelled",
        "OpenCode session was already cancelled",
    )
}
