import { Component, computed, inject, input, OnChanges, signal } from '@angular/core';
import { Host, HostsService, TrustReview } from './hosts.service';

@Component({
  selector: 'tower-host-trust',
  template: `
    <details class="break-all">
      <summary>Verify SSH host key</summary>
      <p>Get the server’s SHA256 fingerprint from the provider console or administrator.
        Enroll the verified key in known_hosts outside Admin-Tower. This local check makes no connection.
        OpenSSH still verifies the server on every connection.</p>
      <label>Expected server fingerprint
        <input class="w-full" maxlength="64" placeholder="SHA256:…" [value]="expected()"
          [disabled]="accepted() || pending()" (input)="resetRotation(); expected.set($any($event.target).value.trim())">
      </label>
      <button type="button" class="underline" [disabled]="pending()" (click)="check()">{{ accepted() ? 'Verify replacement in known_hosts' : 'Check known_hosts' }}</button>
      @if (error()) { <p role="alert">{{ error() }}</p> }
      @if (review(); as result) {
        <p>Saved keys for {{ result.address }} · port {{ result.port }}</p>
        @for (key of result.keys; track $index) {
          <p>{{ key.algorithm }} · {{ key.kind }} · <code>{{ key.fingerprint }}</code></p>
        } @empty { <p>No saved key. Verify and enroll the server key before connecting.</p> }
        <p role="status">{{ verdict() }}</p>
        @if (completed()) { <p role="status">Rotation verified in the local file. Old key {{ oldKey() }} · New key {{ expected() }}</p> }
        @if (!accepted() && !completed() && candidates().length) {
          <details>
            <summary>Review key rotation</summary>
            <p>Enter the proposed replacement above. Compare it with independent evidence from the provider console.</p>
            <label>Old fingerprint
              <select [value]="oldKey()" (change)="resetRotation(); oldKey.set($any($event.target).value)">
                <option value="">Choose the key being replaced</option>
                @for (key of candidates(); track $index) { <option [value]="key.fingerprint">{{ key.algorithm }} · {{ key.fingerprint }}</option> }
              </select>
            </label>
            <p>Proposed fingerprint · {{ expected() || 'Missing' }}</p>
            <label>Independently verified fingerprint
              <input maxlength="64" class="w-full" [value]="evidence()" (input)="confirmed.set(false); evidence.set($any($event.target).value.trim())">
            </label>
            <label><input type="checkbox" [checked]="confirmed()" (change)="confirmed.set($any($event.target).checked)">
              I verified this change through a separate trusted channel.</label>
            <p>Only a new, unrevoked fingerprint matching the independent evidence can be accepted.</p>
            <button type="button" class="underline" [disabled]="!canAccept() || pending()" (click)="acceptRotation()">Accept rotation review</button>
          </details>
        }
      }
      @if (accepted()) {
        <p>Reviewed old key · {{ oldKey() }}</p><p>Reviewed new key · {{ expected() }}</p>
        <p>Update known_hosts independently, then verify the replacement above. The old key must no longer be trusted.</p>
        <button type="button" [disabled]="pending()" (click)="resetRotation()">Cancel review</button>
      }
    </details>
  `,
})
export class HostTrust implements OnChanges {
  private revision = 0;
  ngOnChanges() {
    ++this.revision;
    this.snapshot.set(null);
    this.expected.set('');
    this.error.set('');
    this.resetRotation();
  }
  readonly oldKey = signal('');
  readonly evidence = signal('');
  readonly confirmed = signal(false);
  readonly accepted = signal(false);
  readonly completed = signal(false);
  readonly candidates = computed(() => {
    const keys = this.review()?.keys ?? [];
    return keys.filter(key => key.kind === 'host' && !keys.some(other =>
      other.kind === 'revoked' && other.fingerprint === key.fingerprint));
  });
  readonly canAccept = computed(() => this.confirmed() &&
    /^SHA256:[A-Za-z0-9+/]{43}$/.test(this.expected()) &&
    this.evidence() === this.expected() &&
    this.candidates().some(key => key.fingerprint === this.oldKey()) &&
    !this.review()?.keys.some(key => key.fingerprint === this.expected()));

  resetRotation() {
    this.accepted.set(false);
    this.confirmed.set(false);
    this.completed.set(false);
    this.evidence.set('');
    this.oldKey.set('');
  }

  acceptRotation() {
    if (this.canAccept() && !this.pending()) this.accepted.set(true);
  }

  readonly host = input.required<Host>();
  private readonly service = inject(HostsService);
  readonly expected = signal('');
  readonly pending = signal(false);
  readonly error = signal('');
  private readonly snapshot = signal<TrustReview | null>(null);
  readonly review = computed(() => {
    const result = this.snapshot();
    const settings = this.host().settings;
    return result?.address === settings.address.toLowerCase() && result.port === settings.port ? result : null;
  });
  readonly verdict = computed(() => {
    const expected = this.expected();
    if (!/^SHA256:[A-Za-z0-9+/]{43}$/.test(expected)) return 'Enter a complete SHA256 fingerprint.';
    const matches = this.review()?.keys.filter(key => key.fingerprint === expected) ?? [];
    if (matches.some(key => key.kind === 'revoked')) return 'Key revoked. Stop and contact the administrator.';
    return matches.some(key => key.kind === 'host')
      ? 'Verified match with a saved host key.'
      : 'No matching saved host key. Verify independently before connecting.';
  });

  async check() {
    if (this.pending()) return;
    if (!this.accepted()) this.resetRotation();
    const revision = this.revision;
    this.pending.set(true);
    this.snapshot.set(null);
    this.error.set('');
    try {
      const result = await this.service.hostTrust(this.host().id);
      if (revision !== this.revision) return;
      this.snapshot.set(result);
      if (!this.review()) this.error.set('Endpoint changed. Refresh the inventory.');
      else if (this.accepted()) {
        const trusted = this.candidates().map(key => key.fingerprint);
        if (trusted.includes(this.expected()) && !trusted.includes(this.oldKey())) {
          this.completed.set(true);
          this.accepted.set(false);
        } else this.error.set('Rotation incomplete. Check the old and new entries independently.');
      }
    } catch (error) {
      this.error.set(typeof error === 'string' ? error : 'Could not check the local trust file.');
    } finally { this.pending.set(false); }
  }
}
