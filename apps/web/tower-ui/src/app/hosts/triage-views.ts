import { Injectable, signal } from '@angular/core';

export interface TriageView {
  name: string;
  search: string;
  tag?: string;
  ping?: string;
  attentionOnly: boolean;
  sort: 'name' | 'address' | 'username';
  columns?: string[];
  layout: 'cards' | 'list';
}

const STORAGE_KEY = 'admin-tower.triage-views.v1';

@Injectable({ providedIn: 'root' })
export class TriageViews {
  readonly views = signal<TriageView[]>(this.load());

  private load(): TriageView[] {
    try {
      const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? '[]');
      if (!Array.isArray(saved)) return [];
      return saved.filter((view): view is TriageView => !!view &&
        typeof view.name === 'string' && view.name.length > 0 && view.name.length <= 60 &&
        (view.tag === undefined || typeof view.tag === 'string') &&
        (view.ping === undefined || ['', 'successful', 'unreachable', 'failed', 'timed-out', 'cancelled', 'waiting', 'unchecked', 'changed', 'unavailable'].includes(view.ping)) &&
        typeof view.search === 'string' && typeof view.attentionOnly === 'boolean' &&
        ['name', 'address', 'username'].includes(view.sort) && ['cards', 'list'].includes(view.layout)).slice(0, 20);
    } catch { return []; }
  }

  save(view: TriageView) {
    const name = view.name.trim().slice(0, 60);
    if (!name || this.views().length >= 20 || this.views().some(existing => existing.name === name)) return false;
    this.store([...this.views(), { ...view, name }]);
    return true;
  }

  delete(name: string) { this.store(this.views().filter(view => view.name !== name)); }

  private store(views: TriageView[]) {
    this.views.set(views);
    try { localStorage.setItem(STORAGE_KEY, JSON.stringify(views)); }
    catch { /* Saved views remain available for the current session. */ }
  }
}
