import { DatePipe } from '@angular/common';
import { ReviewReminders } from '../automation/review-reminders';
import { getVersion } from '@tauri-apps/api/app';
import { ChangeDetectorRef, Component, computed, inject, signal, viewChild, ElementRef } from '@angular/core';
import { MatToolbarModule } from '@angular/material/toolbar';
import { MatButtonModule } from '@angular/material/button';
import { MatSidenavModule } from '@angular/material/sidenav';
import { MatListModule } from '@angular/material/list';
import { MatIconModule } from '@angular/material/icon';
import { MatDividerModule } from '@angular/material/divider';
import { BreakpointObserver } from '@angular/cdk/layout';
import { toSignal } from '@angular/core/rxjs-interop';
import { map } from 'rxjs';
import { Router, RouterLink, RouterLinkActive } from '@angular/router';

import { invoke } from '@tauri-apps/api/core';
import { HostsService } from '../hosts/hosts.service';
import { AutomationService } from '../automation/automation.service';
import { MaintenanceNotifications } from '../automation/maintenance-notifications';
import { AUTOMATION_TASKS } from '../automation/tasks';
import { MAINTENANCE_ACTIONS, MaintenanceEntry } from '../automation/maintenance-entry';

interface SearchResult {
  id: string;
  type: 'Host' | 'Group' | 'Task' | 'Run';
  label: string;
  detail?: string;
  route: string[];
  params?: Record<string, string>;
}

const taskResults: SearchResult[] = [
  ...AUTOMATION_TASKS.map(task => ({
    id: task.id, type: 'Task' as const, label: task.name, detail: task.description, route: [task.route],
  })),
  { id: 'inbox', type: 'Task', label: 'Maintenance inbox', route: ['/automation/inbox'] },
];

@Component({
  selector: 'tower-navigation',
  templateUrl: './navigation.component.html',
  host: { '(document:keydown)': 'shortcut($event)' },
  styleUrl: './navigation.component.scss',
  imports: [DatePipe,
    MatToolbarModule,
    MatButtonModule,
    MatSidenavModule,
    MatListModule,
    MatIconModule,
    MatDividerModule,
    RouterLink, RouterLinkActive,
  ]
})
export class NavigationComponent {
  readonly compact = toSignal(inject(BreakpointObserver).observe('(max-width: 760px)').pipe(map(result => result.matches)), { initialValue: false });
  private readonly changes = inject(ChangeDetectorRef);
  private readonly inventory = inject(HostsService);
  readonly desktop = this.inventory.desktop;
  readonly reminders = inject(ReviewReminders);
  readonly notifications = inject(MaintenanceNotifications);
  private readonly automation = inject(AutomationService);
  private readonly router = inject(Router);
  private readonly dialog = viewChild.required<ElementRef<HTMLDialogElement>>('palette');
  private readonly search = viewChild.required<ElementRef<HTMLInputElement>>('search');
  private opener: HTMLElement | null = null;
  private generation = 0;
  private readonly records = signal<SearchResult[]>([]);
  readonly desktopVersion = signal('');

  async openAbout(dialog: HTMLDialogElement) {
    dialog.showModal();
    try {
      this.desktopVersion.set(await getVersion());
    } catch {
      this.desktopVersion.set('Unavailable');
    }
  }

  readonly query = signal('');
  readonly pending = signal(false);
  readonly warning = signal(false);
  readonly results = computed(() => {
    const terms = this.query().toLocaleLowerCase().trim().split(/\s+/).filter(Boolean);
    return [...taskResults, ...this.records()].filter(item => {
      const text = [item.type, item.id, item.label, item.detail].join(' ').toLocaleLowerCase();
      return terms.every(term => text.includes(term));
    }).slice(0, 40);
  });

  shortcut(event: KeyboardEvent) {
    if ((!event.ctrlKey && !event.metaKey) || event.altKey || event.key.toLowerCase() !== 'k') return;
    if (document.querySelector('dialog[open]')) return;
    event.preventDefault();
    void this.openSearch();
  }

  async openSearch() {
    const dialog = this.dialog().nativeElement;
    if (dialog.open) return;
    this.opener = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.query.set('');
    this.search().nativeElement.value = '';
    this.records.set([]);
    this.warning.set(false);
    this.pending.set(this.inventory.desktop);
    dialog.showModal();
    this.search().nativeElement.focus();
    if (!this.inventory.desktop) return;
    const generation = ++this.generation;
    const [hosts, groups, history] = await Promise.allSettled([
      this.inventory.list(),
      this.automation.groups(),
      invoke<Record<string, MaintenanceEntry[]>>('search_maintenance_history'),
    ]);
    if (generation !== this.generation || !dialog.open) return;
    const records: SearchResult[] = [];
    if (groups.status === 'fulfilled') for (const group of groups.value) {
      records.push({ id: group.id, type: 'Group', label: group.name, detail: group.matchingTag,
        route: ['/hosts'], params: { group: group.id } });
    }
    if (hosts.status === 'fulfilled') for (const host of hosts.value) {
      const { name, address, tags } = host.settings;
      records.push({ id: host.id, type: 'Host', label: name, detail: [address, ...(tags ?? [])].join(' · '),
        route: ['/hosts', host.id] });
      if (history.status === 'fulfilled') for (const run of history.value[host.id] ?? []) {
        records.push({ id: [host.id, run.action, run.id].join('/'), type: 'Run', label: MAINTENANCE_ACTIONS[run.action],
          detail: [name, run.state, run.id].join(' · '), route: ['/hosts', host.id], params: { run: run.id } });
      }
    }
    this.records.set(records);
    this.warning.set([hosts, groups, history].some(result => result.status === 'rejected'));
    this.pending.set(false);
    this.changes.detectChanges();
  }

  updateQuery(event: Event) {
    if (event.target instanceof HTMLInputElement) this.query.set(event.target.value);
    this.changes.detectChanges();
  }

  cancelSearch(event: Event) {
    event.preventDefault();
    this.dialog().nativeElement.close();
  }

  closeSearch() {
    ++this.generation;
    this.opener?.focus();
    this.opener = null;
  }

  openResult(result: SearchResult) {
    this.dialog().nativeElement.close();
    void this.router.navigate(result.route, { queryParams: result.params });
  }

  moveSearchFocus(event: KeyboardEvent) {
    const buttons = Array.from(this.dialog().nativeElement.querySelectorAll<HTMLButtonElement>('.search-result'));
    const index = buttons.findIndex(button => button === event.target);
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      this.cancelSearch(event);
      return;
    }
    if (event.key === 'Enter' && event.target === this.search().nativeElement && buttons.length) {
      event.preventDefault();
      buttons[0].click();
    }
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    event.preventDefault();
    const next = index + (event.key === 'ArrowDown' ? 1 : -1);
    (buttons[next] ?? this.search().nativeElement).focus();
  }
}
