# ZeroCollab — completion plan

**Approved 20 December 2026.** Development starts from 0.10.7 at 007912ca. The owner asked both independent reviewers to challenge the coordinator and keep the project on track throughout implementation.

My recommendation is to retain the existing Rust implementation, fundamentally correct the architectural problems that are producing regressions, restore outstanding functionality, and complete one thoroughly verified release.

We should also establish a development methodology that makes subsequent improvements substantially more dependable.

Version 0.10.7 should remain installed while we do this. It will serve as a comparison baseline, with its known defects documented. We won't assume everything in it works correctly.

---

# 1. Define the finished product

The fundamental objective is for you to be able to give a team of frontier agents an extremely ambitious objective, provide access to the relevant resources, and leave them to work together effectively for extended periods.

You should be able to return hours or days later and immediately understand what they've accomplished, what they're investigating, where they disagree, and whether anything genuinely needs your attention.

The finished application should satisfy these principles.

| Principle | Expected behavior |
|---|---|
| Agent autonomy | Agents exercise their intelligence and judgment using their full authorized capabilities. |
| Natural collaboration | Agents communicate, debate, delegate and coordinate naturally. |
| Persistent intelligence | Projects retain their accumulated knowledge, decisions, evidence and history. |
| Reliability | Work survives interruptions, long execution periods and application restarts. |
| Accountability | Claims about work performed can be checked against actual execution records. |
| Scalability | Large projects, extensive histories and multiple simultaneous contributors remain manageable. |
| User control | You can direct, interrupt, inspect, correct and override the team whenever necessary. |
| Simplicity | Complex capabilities remain accessible without overwhelming the primary interface. |
| Continuity | Existing useful functionality and historical project data are preserved. |

## Establish an authoritative product specification

Before changing implementation, consolidate the following into a version-controlled specification.

- Your original ZeroCollab objectives and subsequent corrections.
- The entire pre-Rust implementation and its useful capabilities.
- The final combined implementation before removal of the previous application.
- The current Rust implementation.
- The existing independent engineering reviews.
- Actual historical workflows and usage.
- Your requirements arising from Model Lens, Raven and other projects.
- Your standing instructions concerning agent autonomy.

Each capability will have an explicit disposition and verifiable expected behavior.

We will preserve your intentions even where the previous implementation failed to achieve them.

---

# 2. Establish why regressions keep happening

This is the first engineering investigation I would undertake.

We already have extensive historical evidence from the development work and independent reviews. We should use that evidence to identify systemic problems before making further corrections.

## Investigate the defect history

For every significant historical defect, establish:

- What failed.
- Where the underlying problem originated.
- Whether it was an existing defect, regression or incomplete implementation.
- Which changes introduced or exposed it.
- Why existing verification missed it.
- Whether the same design creates vulnerabilities to similar correctness failures elsewhere.
- What architectural change could eliminate that category of problem.

The investigation should include defects introduced during the work we just completed.

### Known examples

| Observed problem | Engineering issue to investigate |
|---|---|
| Hypothetical agent responses triggered actions | Conversation and execution are improperly coupled. |
| Fixing hypothetical responses broke legitimate handoffs | Application behavior depends on interpreting arbitrary English. |
| Clicking Send lost keyboard focus | Interaction behavior and automated verification diverged. |
| Provider replies completed while client processes remained open | Provider lifecycle handling is inconsistent. |
| Paired and local workers rejected valid panel requests | Different execution paths have incompatible assumptions. |
| Supervisor conclusions overstated agreement | Reported conclusions can diverge from independently recorded evidence. |
| Agent tools were restricted without authorization | Capability configuration and inheritance are fragmented. |
| Background scheduling could become blocked | Application presentation and execution are insufficiently independent. |

We should also investigate my own supervision decisions, including why I repeatedly attempted narrow corrections, accepted inadequate verification and continued expanding release scope.

**Deliverable:** A prioritized architectural correction plan grounded in reproduced failures and actual source history.

---

# 3. Establish the engineering team

I would retain the three-provider engineering approach, with clearer responsibilities and independent judgment.

| Participant | Primary responsibility |
|---|---|
| GPT-6.3 Astra XHigh | Engineering coordination, architecture, implementation, integration and investigation of previous failures |
| Claude Opus 5.5 High | Independent architecture assessment, product design, interface design, workflow quality and implementation review |
| Gemini Neon XHigh | Independent verification, behavioral comparisons, reliability testing, adversarial evaluation and regression detection |

These responsibilities can overlap. Each participant can challenge the architecture, implementation, verification methods and supervisor.

Opus should have substantial authority over the interface redesign, including proposing alternative designs and challenging existing assumptions.

### Operating conditions

Every participant receives:

- Your complete original instructions and corrections.
- Direct access to the relevant repositories and historical implementations.
- Existing reviews, measurements, failures and raw evidence.
- Full authorized tools, including Linework.
- Their requested provider, model and reasoning effort.
- Their fully capable execution mode.
- Freedom to pursue relevant evidence and alternative solutions.
- Your standing rules propagated through nested delegation.

No invented limits on tools, reasoning, input, output, execution time, retries, turns, investigative methods or context.

We will verify actual execution settings and tool usage throughout the work.

Independent assessments should be preserved before reconciliation. The supervisor's recommendations and decisions are themselves subject to review.

---

# 4. Correct the underlying architecture

This is where the most important changes should happen.

## 4.1 Separate intelligence from infrastructure

**The agents provide the intelligence. ZeroCollab provides dependable infrastructure.**

Agents should be free to communicate however they find productive.

The application should handle the mechanical responsibilities of delivering communication, maintaining state, executing requested operations and preserving evidence.

```text
                    You
                     │
              ZeroCollab UI
                     │
      ┌──────────────┴──────────────┐
      │                             │
  Conversations              Project operations
      │                             │
  Natural language          Explicit actions
  Discussion                Assignments
  Debate                    Delegation
  Planning                  Task updates
  Research                  Decisions
      │                     Scheduling
      └──────────────┬──────────────┘
                     │
             Persistent project
                     │
           Execution and evidence
                     │
       ┌─────────────┼─────────────┐
       │             │             │
     Codex         Claude        Gemini
       │             │             │
       └──── Full agent capabilities ────┘
```

### Eliminate conversational interpretation

Retire the architecture that attempts to identify operational instructions by analyzing arbitrary conversational prose.

Agents can discuss hypothetical actions, quote examples, debate decisions and explain possibilities freely.

Actual application operations can use the existing room tools and explicit programmatic interfaces.

An agent saying another agent might finish a task should have no unintended effect on the task's state.

The agent responsible for completing the task can directly update it.

This should eliminate the entire recurring problem with English phrase recognition.

It must preserve natural conversation, autonomous delegation and existing useful automation.

## 4.2 Establish consistent project state

Create a consistent authoritative representation of:

- Projects and associated resources.
- Agents and their identities.
- Conversations.
- Tasks and assignments.
- Dependencies.
- Execution attempts.
- Decisions and evidence.
- Approvals and exceptions.
- Scheduling and recovery.

The board, chat, activity views, provider integrations and programmatic tools should reflect the same underlying state.

Changing something through one interface should be reflected accurately everywhere else.

## 4.3 Make execution resilient

Address reliability systematically across the entire execution lifecycle.

- Durable task delivery and acknowledgment.
- Recovery of interrupted operations.
- Preservation of completed provider responses.
- Reconnection to ongoing sessions where supported.
- Detection and reconciliation of duplicate deliveries.
- Recovery after crashes and restarts.
- Preservation of background work.
- Accurate handling of provider errors and temporary unavailability.
- Reconciliation of uncertain external actions before repeating them.
- Continued operation when the interface is minimized or inactive.

The application should understand the difference between an operation being requested, started, completed, verified and successfully delivered.

## 4.4 Unify execution paths

Review and reconcile execution through:

- Local signed-in provider clients.
- Local model servers.
- Paired computers.
- Remote workers.
- Independent reviews.
- Research panels.
- Direct conversations.
- Autonomous project execution.
- Scheduled work.
- Nested delegation.

Equivalent operations should have equivalent semantics wherever the relevant capabilities exist.

Provider-specific advantages should remain available.

---

# 5. Complete agent autonomy and provider integration

This deserves its own workstream given the problems you've experienced repeatedly.

## Default behavior

Agents should receive their full authorized capabilities by default.

We will inspect every layer that can affect those capabilities.

| Area | Required outcome |
|---|---|
| Reasoning | Selected model and reasoning effort preserved throughout execution |
| Tools | Full available provider tools, MCP integrations and installed capabilities |
| Files | Direct access to relevant repositories, evidence and working directories |
| Context | Original directions, corrections, relevant history and independently navigable evidence |
| Delegation | Complete requirements and capabilities propagated to descendants |
| Execution | No arbitrary application-imposed runtime or turn ceilings |
| Output | Complete available results retained and accessible |
| Recovery | Original assignment, provider, model and capabilities preserved through retries |
| Availability | Actual provider readiness and errors represented accurately |

### User-authorized exceptions

Support explicit exceptions at appropriate scopes.

- Project.
- Task.
- Individual experiment.
- Specific assignment or execution.

Exceptions should be understandable, attributable, inspectable and revocable.

An experiment requiring a specific constraint can receive that constraint without accidentally changing ordinary operation elsewhere.

### Prevent artificial restrictions from propagating unnoticed

ZeroCollab should make it possible to inspect:

- Original user instructions.
- Actual delegated instructions.
- Changes introduced by supervisors.
- Available and invoked tools.
- Requested and reported models.
- Execution settings.
- Provider denials and errors.
- Evidence accessed.
- Nested assignments where observable.

Suspected unauthorized restrictions should be visible and correctable without introducing another collection of arbitrary execution barriers.

### Complete provider support

Verify real functionality using the signed-in clients and available infrastructure.

This includes automatic management, independent investigation, specialist roles, long-running assignments, Linework access, background operations, tool discovery, project interaction and recovery.

We also need to resolve the current room operations that merely record requests for repository, release, browser and team-building actions. Their intended workflows should actually work end to end, with accurate reporting of what was performed.

---

# 6. Complete the actual product functionality

Use the historical comparison to establish the entire capability inventory.

The following is the minimum breadth of that comparison.

| Product area | Functionality to complete and verify |
|---|---|
| Projects | Creation, switching, organization, associated folders, multiple repositories and settings |
| Teams | Persistent identities, specialist roles, provider selection, model selection and team configuration |
| Collaboration | Direct messages, group discussion, mentions, delegation, follow-up and autonomous coordination |
| Tasks | Kanban, assignment, status, dependencies, priorities, subtasks, handoffs and completion |
| Development | Git integration, worktrees, changes, reviews, testing and coordinated implementation |
| Research | Independent assessments, critiques, evidence, competing hypotheses, replication and decisions |
| Knowledge | Persistent project memory, historical results, references, negative findings and search |
| Execution | Scheduling, checkpoints, continued work, background activity and recovery |
| Supervision | Manager behavior, steering, review of progress and correction of assignments |
| Observability | Live activity, provider sessions, tool usage, execution history, errors and resource use |
| Files and media | Attachments, images, references, markup, relevant voice and media workflows |
| Integrations | MCP, installed tools, plugins, external capabilities and paired machines |
| Migration | Existing projects, conversation imports, history preservation, backup and restore |
| Distribution | Installation, upgrading, launching, repairing and preserving user data |

Every previously implemented feature that is missing, incomplete or deliberately changed should be accounted for.

A historical feature cannot quietly disappear because reproducing it is difficult.

---

# 7. Complete the interface redesign

I would have Opus lead the product and interaction design work, with the other reviewers independently evaluating it.

The current interface should be treated as an implementation under evaluation. We should retain what genuinely works well.

## Design objectives

- Immediately understandable.
- Visually polished.
- Fast to navigate.
- Minimal unnecessary text.
- Clear visual hierarchy.
- Useful at a glance.
- Comfortable during extended use.
- Responsive with large projects.
- Consistent mouse and keyboard behavior.
- Detailed information available when wanted.

No developer notes, internal explanations, implementation commentary or unnecessary instructional prose scattered throughout the product.

## The primary experience

### Board

Your preferred Kanban layout remains central.

- Open.
- Working.
- Blocked.
- Review.
- Done.

Compact cards with meaningful visual information.

Agent identities, active work, priorities, dependencies, progress and handoffs should be recognizable without opening every task.

Support intuitive dragging, editing, assignment, filtering and inspection.

### Live

Restore and improve the enjoyable aspects of the pre-Rust live interactions.

- Distinct specialist identities.
- Animated activity.
- Visible collaboration and handoffs.
- Conversations between agents.
- Current work and meaningful progress.
- Easy transition into detailed activity.
- Independent or detached viewing where useful.

It should feel like watching an active team working together.

### Chat

Make communication as effortless as a good modern messaging application.

- Natural conversation.
- Individual agents and groups.
- References, files and attachments.
- Reliable message delivery.
- Persistent drafts.
- Clear responses and active participants.
- Easy conversion of conversation into work.

### Project inspection

Make deeper information available through contextual views.

- Task details.
- Agent histories.
- Research evidence.
- Changes and reviews.
- Execution records.
- Project knowledge.
- Settings.

These capabilities should remain accessible without dominating the primary experience.

## Design verification

Compare actual rendered interfaces and installed applications using equivalent realistic projects.

Evaluate the original application, the current Rust application and the proposed design against the same activities.

Measure navigation effort, discoverability, comprehensibility, interaction reliability and responsiveness.

The design should be assessed visually and through real usage.

---

# 8. Build a comprehensive regression prevention system

This needs to become a permanent engineering capability of ZeroCollab.

We should extend the existing Rust tests and verification infrastructure wherever practical.

## Eight complementary forms of verification

| Verification | Purpose |
|---|---|
| Unit tests | Verify individual behaviors and calculations |
| Integration tests | Verify complete interactions between components |
| Historical comparison tests | Detect loss of previously working functionality |
| Property and state-machine tests | Exercise unexpected combinations and sequences of operations |
| Fault injection | Verify recovery from interruptions and failures |
| Installed application tests | Exercise real user-facing behavior |
| Live provider tests | Establish effective model, tool and collaboration behavior |
| Long-running scenario tests | Evaluate sustained operation and accumulated state |

## Test the verification itself

This is particularly important.

An earlier ZeroCollab evaluation recorded in your project history had all the original checks passing. Revised checks subsequently accepted only two of three deliveries in each comparison group. That historical result is a useful warning about the quality of the checks themselves.

We should deliberately introduce representative defects into disposable test copies and establish whether the verification detects them.

Examples include:

- Silently dropping a message.
- Losing a pending assignment.
- Substituting a different provider.
- Removing an agent's tool access.
- Incorrectly reporting task completion.
- Claiming consensus despite missing participants.
- Losing a project decision during recovery.
- Preventing a user from continuing to type after clicking Send.
- Repeating previously completed work after a restart.
- Incorrectly discarding a legitimate assignment.

A verification method that fails to detect an applicable planted fault needs improvement.

## Preserve every meaningful regression

For each confirmed defect:

1. Preserve the original reproduction.
2. Establish the expected behavior independently.
3. Demonstrate the failure where reproducible.
4. Determine the underlying cause.
5. Correct the implementation.
6. Verify the original failure and the broader class of related failures.
7. Preserve the regression coverage permanently.
8. Obtain independent verification for consequential changes.

Changes to existing tests must themselves be reviewed when they alter the meaning of success.

We will preserve failed results, including failures that disappear on subsequent attempts.

---

# 9. Verify realistic long-running research and development

We need representative projects that exercise ZeroCollab as an integrated system.

## Scenario A — Model Lens

An isolated research environment modeled on the actual structure and complexity of Model Lens.

Include:

- Hundreds of research references.
- Extensive experimental records.
- Large source repositories.
- Historical decisions.
- Failed experiments.
- Conflicting analyses.
- Multiple independent specialists.
- Long-running objectives.
- Changing research priorities.
- Incomplete and misleading supervisory briefings.

The team must independently investigate the evidence, discover relevant contradictions, challenge incorrect conclusions, preserve findings and make defensible decisions.

Verify that the supervisor can be reviewed as thoroughly as the other participants.

The existing synthetic investigation is a useful starting point. Expand it to cover the outstanding requirements.

Actual ongoing Model Lens experiments remain undisturbed.

## Scenario B — Ambitious software development

Give a multi-provider team responsibility for a substantial development objective involving multiple repositories.

Exercise:

- Planning and decomposition.
- Parallel implementation.
- Isolated Git worktrees.
- Dependencies and coordination.
- Independent code review.
- Testing and debugging.
- Resolving conflicting changes.
- Continued work after interruptions.
- Integration and final verification.

Judge the actual resulting software and repository state.

## Scenario C — Extended unattended operation

Run representative work through normal operational disruptions.

- Extended provider calls.
- Large outputs.
- Context compaction.
- Provider interruptions.
- Concurrent activity.
- Scheduled wakeups.
- Closing and reopening the application.
- Operating system restarts.
- Network interruptions.
- Workers temporarily disappearing.
- User corrections during active work.

Measure actual durations, recovery behavior, lost work, duplicated work, responsiveness and required human interventions.

Continue meaningful verification across the relevant operating periods. We will distinguish demonstrated endurance from projected endurance.

## Scenario D — Historical project recovery

Use preserved copies of real historical ZeroCollab projects.

Verify every relevant category of historical information, including the previously unmatched import records.

Check both the underlying data and what a user can actually retrieve through the application.

---

# 10. Establish engineering quality and performance

Apply your own-stack engineering methodology throughout the work.

### Rust engineering

- Clear component responsibilities.
- Consistent interfaces.
- Appropriate ownership and concurrency.
- Maintainable error handling.
- Durable storage.
- Reliable resource management.
- Elimination of duplicated and obsolete implementation paths.

### Performance

Measure meaningful workloads before optimizing them.

- Application startup.
- Board interaction.
- Large project loading.
- Chat history.
- Live activity.
- Task scheduling.
- Database operations.
- Search.
- Memory consumption.
- CPU usage.
- UI responsiveness.
- Multiple simultaneous agents.

Use first-principles estimates, profiling, actual measurements and independent correctness checks.

Existing measurements of the 501-card project already indicate that substantial improvements are possible. We need to verify that improvements survive realistic application usage.

### Data integrity and security

Verify project isolation, persistence, migrations, backups, recovery, credential handling and evidence integrity.

Preserve fully capable agent operation. Address actual problems through appropriate engineering, without adding arbitrary restrictions or unnecessary approval mechanisms.

---

# 11. Change how we manage development and releases

This is essential to preventing another endless cycle.

## One application and one maintained codebase

- One maintained Rust application.
- One authoritative repository.
- One current installed release.
- One archived pre-Rust implementation and installer.
- Temporary development branches and worktrees only when useful.
- Generated builds and test artifacts kept outside maintained source.
- Private evidence and provider transcripts kept outside the public repository.

## Preserve a stable installed application

Keep the current installed version available while developing the successor.

Use isolated environments for development builds, installer verification, realistic projects and destructive recovery tests.

We should be able to perform substantial engineering work without repeatedly replacing your working installation or interrupting your desktop.

## Group changes coherently

Instead of repeatedly publishing small releases in response to individual findings, integrate complete architectural corrections and related functionality into a development candidate.

Verify the candidate as a whole.

## Maintain an explicit scope

| Finding | Treatment |
|---|---|
| Existing requirement missing | Complete it |
| Confirmed regression | Correct it and preserve coverage |
| Architectural defect affecting required functionality | Address the underlying design |
| Genuine release blocker | Resolve and independently verify |
| Newly proposed optional enhancement | Record separately for future consideration |
| Consequential unresolved product decision | Present the tradeoff to you |

We won't redefine existing requirements as optional enhancements to make completion easier.

We also won't continuously extend the current release with unrelated ideas simply because an agent discovers something else it could improve.

## Version control and cleanup

Keep all durable product work committed, organized and pushed.

Use Layers, Git, Linework and Runway as applicable.

Continue using the designated E drive locations for heavy builds, test data and scratch work.

Complete authorized cleanup of superseded builds and disposable workspaces while preserving unique evidence, active work, historical sources and previously established cleanup holds.

---

# 12. Independent final release verification

Once the agreed functionality and architectural corrections are integrated, establish a specific release candidate.

Opus, Neon and I will independently evaluate the same candidate against the established requirements.

The verification will cover:

- Actual release source revision.
- Actual release binaries.
- Actual packaged installer.
- Actual installed application.
- Realistic user workflows.
- Live provider behavior.
- Historical functionality.
- Long-running operation.
- Recovery and migration.
- Previously reproduced failures.
- Agent autonomy and effective capabilities.
- Interface quality.
- Remaining known issues.

Each reviewer must be free to investigate and challenge any aspect of the product.

We will preserve disagreements and investigate the evidence behind them. Agreement between reviewers alone does not establish correctness.

If substantive corrections are necessary, we will accurately identify which previous verification results are affected, repeat that verification, and run the complete applicable release regression suite against the final candidate.

We won't restart the entire architectural investigation for every individual correction.

---

# 13. Define completion

This is the proposed release acceptance standard.

| Requirement | Evidence of completion |
|---|---|
| Product scope | All agreed capabilities accounted for and implemented |
| Historical functionality | Verified preservation or intentional improvement of useful behavior |
| Agent autonomy | Actual execution demonstrates the intended capabilities and settings |
| Collaboration | Real multi-provider teams successfully complete substantial assignments |
| Research | Independent investigation and evidence-backed decision-making demonstrated |
| Reliability | Representative interruptions and recovery scenarios pass |
| Persistence | Historical and newly accumulated work remains accessible and intact |
| Interface | Real installed workflows demonstrate usability and meaningful improvement |
| Performance | Representative workloads remain responsive and sustainable |
| Regression prevention | Existing regressions and representative planted faults are detected |
| Installation | Installation, upgrading and preservation of user data verified |
| Independent review | Findings reconciled against the actual release candidate |
| Repository | Organized, committed, pushed and cleaned |
| Remaining issues | Explicitly disclosed, with no concealed requirements or unresolved release blockers |

No responsible engineering process can guarantee that software contains absolutely zero undiscovered defects.

We can insist that every agreed requirement has meaningful evidence, every known consequential defect is addressed, and no verification result is misrepresented.

These are engineering acceptance criteria. They do not introduce runtime restrictions on the agents using ZeroCollab.

---

# 14. Execution sequence

I would organize the work into the following phases, with compatible work proceeding in parallel.

| Phase | Work | Deliverable |
|---|---|---|
| **1. Baseline** | Consolidate requirements, historical evidence and current behavior | Authoritative product specification and capability inventory |
| **2. Diagnosis** | Investigate regression history, architecture and engineering failures | Root-cause assessment and correction designs |
| **3. Verification foundation** | Establish independent behavioral tests, historical comparisons and fault detection | Dependable regression coverage |
| **4. Architecture** | Correct communication, execution, persistence, recovery and provider integration | Reliable application foundation |
| **5. Product completion** | Restore and complete outstanding workflows and capabilities | Functionally complete application |
| **6. Experience** | Opus-led design and interaction improvements | Finished user experience |
| **7. System verification** | Research, development, endurance, recovery and migration scenarios | Real-world operational evidence |
| **8. Release qualification** | Independent assessment of a specific integrated candidate | Reconciled release assessment |
| **9. Delivery** | Package, install, verify, publish and clean | Finished ZeroCollab release |

Interface design and independent verification can begin early. Their findings should inform implementation throughout development.

I would establish a credible completion estimate after the baseline and architectural diagnosis. Giving you a precise estimate before that would be guessing.

## Progress reporting

You shouldn't have to ask me every few hours what is happening.

Maintain a concise, persistent completion record covering:

- What has actually been completed.
- What has been independently verified.
- What remains incomplete.
- Known regressions and their status.
- Current work.
- Genuine blockers.
- Remaining expected effort.
- Any material change to the plan.

Report meaningful results and discoveries. Avoid flooding you with command activity and repetitive narration.

---

# 15. What I would explicitly prohibit myself from doing

These are commitments concerning my engineering conduct.

- Declaring a feature complete solely because its unit tests pass.
- Treating source inspection as proof of installed functionality.
- Weakening a test simply because the implementation fails it.
- Removing functionality to simplify testing.
- Concealing unsuccessful attempts behind subsequent successful retries.
- Substituting simulated provider behavior for required live verification.
- Restricting independent investigators without authorization.
- Introducing arbitrary product restrictions.
- Maintaining parallel implementations unnecessarily.
- Encoding increasingly elaborate rules to compensate for architectural mistakes.
- Continually expanding release scope without your direction.
- Claiming comprehensive success when meaningful areas remain unverified.

---

## My recommendation

I think this is the best path to actually finishing ZeroCollab.

The most consequential decision is to **build the product around capable, autonomous agents supported by dependable software infrastructure.** We should stop attempting to reproduce their intelligence through application logic.

The second is to establish an engineering process in which correctness is independently demonstrated and preserved across changes.

The third is to establish a finite release objective that encompasses everything you've actually requested, and then finish it.

I would retain the existing investment, eliminate the architectural problems that keep generating defects, complete the missing capabilities, deliver a genuinely improved interface, and qualify one dependable release.
