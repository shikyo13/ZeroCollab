import { Component, createRef, useMemo, useState, type ReactNode } from 'react';
import { DONE_PREVIEW } from './Lane';
import type { Task } from '../lib/types';
import { CardFollowLayer, type CardFollow } from '../follow/Follow';
import { ACTIVITY_GROUPS, type TaskActivity } from './activity';
import { displayName, type Agents } from './shared';

const CARD_CONTROLS = 'button, a[href], input, select, textarea, [tabindex]';
type FocusSnapshot = { element: HTMLElement; task: string; control: number } | null;

/** Capture before React removes a card from its old section, then restore only lost focus. */
class ActivityFocus extends Component<{ children: ReactNode; filterKey: string }> {
  private root = createRef<HTMLDivElement>();

  getSnapshotBeforeUpdate(): FocusSnapshot {
    const element = document.activeElement;
    if (!(element instanceof HTMLElement) || !this.root.current?.contains(element)) return null;
    const card = element.closest<HTMLElement>('[data-task-id]');
    if (!card?.dataset.taskId) return null;
    return { element, task: card.dataset.taskId, control: [...card.querySelectorAll(CARD_CONTROLS)].indexOf(element) };
  }

  componentDidUpdate(previous: { children: ReactNode; filterKey: string }, _state: unknown, snapshot: FocusSnapshot) {
    if (this.props.filterKey && previous.filterKey !== this.props.filterKey)
      this.root.current?.querySelector('.bd-activity-row')?.scrollIntoView({ block: 'nearest' });
    if (!snapshot || snapshot.element.isConnected || document.activeElement !== document.body) return;
    const card = [...(this.root.current?.querySelectorAll<HTMLElement>('[data-task-id]') ?? [])]
      .find(node => node.dataset.taskId === snapshot.task);
    const control = card?.querySelectorAll<HTMLElement>(CARD_CONTROLS)[snapshot.control]
      ?? card?.querySelector<HTMLElement>('.bd-activity-row');
    control?.focus({ preventScroll: true });
  }

  render() {
    return <div ref={this.root} className="bd-activity-sections">{this.props.children}</div>;
  }
}

export function ActivitySections({ tasks, activity, selected, onOpen, showAllDone, onToggleDone, filterKey, follows, agents }: {
  filterKey: string;
  tasks: Task[];
  showAllDone: boolean;
  onToggleDone: () => void;
  activity: Map<string, TaskActivity>;
  agents: Agents;
  selected: string | null;
  onOpen: (id: string) => void;
  follows?: Map<string, CardFollow>;
}) {
  const [collapsed, setCollapsed] = useState<{ filterKey: string; groups: Set<string> }>(() => ({ filterKey, groups: new Set() }));
  const groups = useMemo(() => {
    const result = new Map<string, Task[]>(ACTIVITY_GROUPS.map(([key]) => [key, []]));
    for (const task of tasks) result.get(activity.get(task.id)?.group ?? '')?.push(task);
    return result;
  }, [tasks, activity]);
  return <ActivityFocus filterKey={filterKey}>
    {!!tasks.length && <nav className="bd-activity-counts" aria-label="Jump to task group">
      {ACTIVITY_GROUPS.map(([key, title]) => {
        const count = groups.get(key)!.length;
        return <button key={key} type="button" disabled={!count} onClick={event => {
          const head = event.currentTarget.closest('.bd-activity-sections')
            ?.querySelector<HTMLButtonElement>(`#bd-activity-${key} button`);
          if (head?.getAttribute('aria-expanded') === 'false') head.click();
          head?.focus({ preventScroll: true });
          head?.scrollIntoView({ block: 'start' });
        }}>{title} <b>{count}</b></button>;
      })}
    </nav>}
    {ACTIVITY_GROUPS.map(([key, title]) => {
      const list = groups.get(key)!;
      if (filterKey && !list.length) return null;
      const shown = key === 'done' && !showAllDone ? list.slice(0, DONE_PREVIEW) : list;
      const closed = collapsed.filterKey === filterKey && collapsed.groups.has(key);
      return <section key={key} className={`bd-activity-section bd-activity-${key}`} aria-labelledby={`bd-activity-${key}`}>
        <h2 id={`bd-activity-${key}`} className="bd-lane-head">
          <button type="button" className="bd-activity-heading" aria-expanded={!closed} aria-controls={`bd-activity-list-${key}`}
            onClick={() => setCollapsed(previous => {
              const next = new Set(previous.filterKey === filterKey ? previous.groups : []);
              if (next.has(key)) next.delete(key); else next.add(key);
              return { filterKey, groups: next };
            })}>
            <span aria-hidden="true">{closed ? '▸' : '▾'}</span>{title}<span className="bd-count">{list.length}</span>
          </button>
        </h2>
        <div id={`bd-activity-list-${key}`} hidden={closed}>
          {shown.map(task => {
            const info = activity.get(task.id)!;
            const state = info.state;
            const follow = follows?.get(task.id);
            const owner = task.owner ? displayName(task.owner, agents) : 'Unclaimed';
            const accent = agents[follow?.live?.agent ?? task.owner]?.color || 'var(--accent)';
            const detail = [state, ...info.reasons].join('\n');
            const shortState = state.startsWith('Waiting for task') ? 'Waiting on task'
              : state.startsWith('Waiting details unavailable') ? 'Wait unspecified'
              : state === 'Next step not running' ? (key === 'planned' ? 'Planned' : 'Not running')
              : state.startsWith('Awaiting review · ') ? 'Review by ' + state.slice('Awaiting review · '.length)
              : state.split(' · ')[0];
            return <div key={task.id} data-task-id={task.id} data-task-status={task.status}
              className={follow?.live ? 'bd-entry is-speaking' : 'bd-entry'}
              style={{ '--agent-color': accent } as React.CSSProperties}>
              <button type="button" className={`bd-activity-row${selected === task.id ? ' is-selected' : ''}`}
                aria-pressed={selected === task.id} onClick={() => onOpen(task.id)}>
                <span className={`bd-row-priority bd-row-priority-${task.priority ?? 2}`} title={`Priority ${task.priority ?? 2}`}>P{task.priority ?? 2}</span>
                <span className="bd-row-title" title={task.title}>{task.title}</span>
                <span className="bd-row-owner" title={task.owner ? '@' + task.owner : owner}>
                  {task.owner && <i style={{ background: agents[task.owner]?.color || 'var(--bd-muted)' }} />}{owner}
                </span>
                <span className="bd-row-state" title={detail} aria-label={detail}>{shortState}</span>
              </button>
              {follow && <div className="bd-row-live">
                <CardFollowLayer follow={follow} agents={agents} part="bubble" />
                <CardFollowLayer follow={follow} agents={agents} part="body" />
              </div>}
            </div>;
          })}
          {key === 'done' && list.length > DONE_PREVIEW && <button type="button" className="bd-btn bd-btn-quiet" onClick={onToggleDone}>
            {showAllDone ? 'Show recent only' : `Show all ${list.length}`}
          </button>}
        </div>
      </section>;
    })}
  </ActivityFocus>;
}
