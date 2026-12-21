# ZeroCollab product requirements

The [approved plan](COMPLETION-PLAN.md) governs the release. Preserve useful behavior from archive/pre-rust-0.1.9 (2bb78eca), the final combined tree (4b18151d) and the Rust baseline (007912ca). The owner's latest corrections take precedence. These requirements describe one Windows application. They are also the reference for independent checks. A test assertion cannot supersede the user outcome.

## A working day

Open an existing project, inspect the last result, connect its other repositories, select persistent specialists and describe a goal. A team can investigate, divide the work, run experiments, compare results, change course and complete work without a human relaying messages. Leave it running and come back later. The board and Live should explain who is working, what changed, which results have been checked and what needs attention. Open the underlying evidence from the work. Correct one assumption, follow the correction through children and pending reviews, and recover from a restart without losing the thread.

## Behavioral contracts

| Area | Required outcome and a way to falsify it |
| --- | --- |
| Project continuity | Switch among populated and empty projects. Check linked folders, identities, permissions, settings and memory after reopen. A late receipt, draft or view must never land in another project. |
| Team and provider choice | Choose specialists with distinct identities, instructions, models, effort, accounts and installed tools. Confirm actual requests, session reuse, Linework reads and outputs across local clients, paired workers, local chat and nested delegation. Show unreported or mismatched identity honestly. A launch flag or tool list alone is insufficient evidence. |
| Autonomy | Preserve original objectives, owner corrections, evidence access and the available toolset in ordinary work, discussions, retry, manager check-ins and child assignments. Include Google. Remove arbitrary limits. An owner-approved exception has exact text, scope, history and revocation. Try changing it during work and verify what the next recipient gets. |
| Conversation | Direct messages, group discussion, references, attachments, agent follow-ups and passive posts work naturally. Preserve the full answer, even when it contains executable-looking examples. The same message sent by pointer, keyboard or programmatic invocation survives reconnect without duplicate delivery or loss of the next draft. |
| Operations | Only an explicit operation requests a change to ownership, scheduling, blocking, completion, approval or publication. A provider finishing its message alone cannot assert success. Bind each action to its actual turn and outcome. Preserve real handoffs, scheduled continuation, parallel tasks, correction, acceptance, review and delivery with files. Test a complete command pasted as chat and the same action through the room tool. |
| Work and scheduling | Create, edit, move, filter and assign cards, preserve dependencies, priorities, archived tasks, nested work and wake times. A paused, corrected or withdrawn task must resist stale actions. An idle or minimized window must not stall unrelated jobs. |
| Development | Use shared and isolated worktrees across linked repositories. Review the exact changes and computed results. Change a file after review and verify which revision would actually be applied. Exercise integration, conflict handling, test results and publication in disposable projects. |
| Project tools | Exercise MCP, CLI, external integrations, skills and plugins. For repository changes, team building, browser actions and releases compare the observed result to the request. Preserve proposal and tracking workflows. A request ID is not proof that an action ran. |
| Research | Routine work proceeds independently. A consequential question can request independent positions before reveal, critiques, a proposal, explicit ballots and reconciliation. Verify missing participants, contrary evidence, abstentions and unresolved objections against the roster. Preserve all submissions and owner corrections. Do not infer consensus from prose. Room visibility is distinct from access by other processes sharing a filesystem. |
| Knowledge | Retrieve old decisions beyond 40 closed discussions, rejected hypotheses, original measurements, failed attempts, negative findings, journal entries, checkpoints and corrections after compaction and restart. Test retrieval of oldest and newest items with projects larger than a single view. |
| Supervision | Inspect actual brief, parent, worker, session, tool calls, results, unverified access, scope warnings, timestamps and reported usage, even after a failure. Separate supervisor claims from observed votes and evidence. Check that a misleading briefing cannot erase primary sources or dissent. Warnings must not halt unrelated work. |
| Resilience | Interrupt a turn before and after a tool effect, delivery, receipt and acknowledgment. Test lost connections, provider outages, partial streams, restart and resumption. Recover committed replies once, surface uncertain external effects, keep checkpoints and detached work available, honor explicit stop. |
| Board | Default to five status columns with compact cards, ownership, priorities, dependencies and activity. Verify pointer drag and keyboard moves, search, focused inspection and return navigation with a large populated project. Keep detail and developer explanations off the main surface. |
| Live and Chat | Distinct animated specialists, visible handoffs, progress, transcript, filters and detached view. Navigate into the actual task. Verify drafts, focus, scrolling, edits and media in the installed app with real input at narrow and wide sizes. |
| Files and media | Open linked sources, references, images, annotations and attachments. Verify backing files, history, voice and relevant media flows, including missing resources. Keep private material in its authorized context. |
| Migration and recovery | Import copies of real historical projects, archived tasks, discussions, provider conversations and evidence. Reconcile every discrepancy by source identity. Preserve originals. Never reactivate historical jobs, credentials or approvals through import. Demonstrate backup and restore. |
| Delivery | One maintained Rust checkout and one release installer. Verify the same candidate on clean install, upgrade and repair, payload hashes, shortcuts, project continuity and real startup. Preserve the archived predecessor. Keep private evidence and generated products outside source control. |

## Scope carried forward from the archive

- Compare signed-in, API and local connections against the archived provider catalog. Test discovery, authentication, actual usage and costs, and any owner-configured spending controls. Preserve the selected effort. The owner requested High for Opus and xHigh for Neon. A blank result from a client must remain visibly unverified until its own session record supplies evidence.
- Verify project switching with drafts and active background work. Check inactive projects, task deletion and recovery, multiple simultaneous workers and reinstating linked folders on a different volume. Chat should retain mentions anywhere in a message, group recipients, autocomplete, direct conversations and imported history.
- Verify saved plugin settings at the agent process, including the Google client. Cover uncommitted changes, per-file review, credentials in exported material and source revisions. Preserve the original evidence in its authorized location.
- Evaluate Windows startup, task switching, tray behavior, saved window bounds, contents of the installer and local file handling in the installed application. Keep portable Rust interfaces working. Other operating systems need independent evidence of behavior.
- Reconcile the legacy demonstration tools and old agent instructions against the shipping application before retiring any assets. Keep an archive reference and preserve unique source.

## How to qualify a revision

The independent reference comes from actual user workflows and the archived behaviors. Reproduce the old failure and plant faults in disposable copies to check that the reference detects them. Compare results for matched inputs. Keep failures and changes to the meaning of a test visible. An opt-in case outside the suite stays unverified until run.

Run the four scenarios in section 9 of the plan. Use an isolated research project with a misleading supervisor, a multi-repository engineering goal, extended work through interruptions, and historical data recovery. Record time actually observed, interventions, lost or repeated work and independently verified outcomes. Do not project short tests into multiweek claims. Preserve the operating environment and active experiments.

For release, reconcile the exact candidate with both independent reviews, the full requirements above and the historical inventory. Classify gaps as reproduced, open, unverified or corrected with evidence. Retain disagreements. Optional additions do not displace agreed capabilities. Keep private measurements and provider transcripts in the project evidence store.

## Baseline failure analysis

| Symptom | Mechanism at 007912ca | Correction to verify |
| --- | --- | --- |
| Examples execute and genuine handoffs are lost | providers.rs extracts decisions from English and JSON. room_scheduler.rs requests an envelope and uses it as authority. | Send ordinary text unmodified. Record turn actions over the existing tool transport and consume them transactionally at delivery. |
| Provider reports can disagree with real outcomes | room_agent.rs groups four distinct tool families into an open ticket. | Observe the relevant backend effect and return a verifiable result. Preserve the distinction between a proposal and its execution. |
| An interpreted vote looks like agreement | room_decisions.rs classifies the opening of a report. | Distinguish an explicit ballot from discussion, bind it to the active question and round, and retain unclassified responses. |
| A UI check passed while mouse users lost input | Semantic invocation skipped pointer focus transitions. | Keep physical pointer, keyboard and accessibility paths distinct. Check the next draft before and after acknowledgment. |
| Workers diverge or stop making progress | Request markers, process termination and window refresh previously had separate assumptions. | Exercise the real local and paired transports, late failures and a sleeping window, then compare durable receipts. |
| A queue error drops other agents | A failed event insert escaped the whole local loop. Interrupting all jobs then discarded unrelated receivers. | Plant one write fault with two workers. Verify both deliveries and events exactly once after recovery. |
| Read operations wait behind writers | The room tool opens an immediate write transaction even to inspect a project. | Exercise concurrent journal access and preserve the attribution trail. |
| Folder changes strand work | A saved goal can still point to the previous volume. | Move a copy and resume from the relinked path. |
| Error text chooses whether to resume | A substring search determines retries for otherwise identical failures. | Keep diagnostics as evidence. Use the active attempt and explicit owner controls for recovery. |
| Provider evidence is incomplete | A requested model or configured plugin can differ from the observed session. | Compare requests, tool calls, actual results and signed-in client records. |
| Background data piles up | Inactive views can retain a complete snapshot for each update. | Preserve individual events and measure pending snapshots with the window minimized. |

## Completion record

The installed 0.10.7 build remains the comparison point. This work is in development.

The two independent baseline reviews reproduced 25 unintended actions in 28 quoted examples and eight missed intended handoffs out of ten. The prior suite also missed six of eight planted behavior changes. A populated project exposed lost card signals, filtered views available only in list mode and imported conversations visible only in history. The comparison covers 85 interface behaviors. Unresolved differences stay open for qualification.

The first integration replaces message interpretation with explicit operations. A signed-in development run passed work from Codex to Gemini to Opus, with a new file and journal observation at every step. The local worker also chose a handoff while quoting a finish command. Earlier failures included rejecting omitted optional arguments and a test that expected part of a message to be discarded. Both are covered by regression cases.

Current work includes the independent regression tests, fault isolation and the first board changes. Remaining work includes integrated provider and recovery checks, the rest of the interaction design, the four scenarios, migration and independent installed qualification. The remaining duration depends on those runs. No release claim or unattended operating duration is inferred from these development results.

Implementation uses Rust, Linework, Layers and Runway with the measurement and fault-checking method in [the project index](INDEX.md). Keep the installed 0.10.7 baseline during development.
