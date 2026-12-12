import { Component, computed, inject, input, signal } from '@angular/core';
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
          (input)="expected.set($any($event.target).value.trim())">
      </label>
      <button type="button" class="underline" [disabled]="pending()" (click)="check()">Check known_hosts</button>
      @if (error()) { <p role="alert">{{ error() }}</p> }
      @if (review(); as result) {
        <p>Saved keys for {{ result.address }} · port {{ result.port }}</p>
        @for (key of result.keys; track $index) {
          <p>{{ key.algorithm }} · {{ key.kind }} · <code>{{ key.fingerprint }}</code></p>
        } @empty { <p>No saved key. Verify and enroll the server key before connecting.</p> }
        <p role="status">{{ verdict() }}</p>
      }
    </details>
  `,
})
export class HostTrust {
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
    this.pending.set(true);
    this.snapshot.set(null);
    this.error.set('');
    try {
      this.snapshot.set(await this.service.hostTrust(this.host().id));
      if (!this.review()) this.error.set('Endpoint changed. Refresh the inventory.');
    } catch (error) {
      this.error.set(typeof error === 'string' ? error : 'Could not check the local trust file.');
    } finally { this.pending.set(false); }
  }
}
