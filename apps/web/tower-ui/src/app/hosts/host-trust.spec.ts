import { TestBed } from '@angular/core/testing';
import { HostsService, TrustReview } from './hosts.service';
import { HostTrust } from './host-trust';

const fingerprint = 'SHA256:CqGIbmM4S5m9Q1/hKAbnG+uXzu4ASXIzGMA8XA7h2UU';
const key = { algorithm: 'ED25519', fingerprint, kind: 'host' as const };

function setup(keys: TrustReview['keys']) {
  const hostTrust = vi.fn().mockResolvedValue({ address: 'example.org', port: 22, keys });
  TestBed.configureTestingModule({ providers: [{ provide: HostsService, useValue: { hostTrust } }] });
  const fixture = TestBed.createComponent(HostTrust);
  fixture.componentRef.setInput('host', { id: 'a', settings: { address: 'example.org', port: 22 } });
  fixture.detectChanges();
  const component = fixture.componentInstance;
  component.expected.set(fingerprint);
  return { component, fixture, hostTrust };
}

it('matches only the saved endpoint and invalidates results on change', async () => {
  const { component, fixture, hostTrust } = setup([key]);
  await component.check();
  expect(hostTrust).toHaveBeenCalledWith('a');
  expect(component.verdict()).toContain('Verified match');
  component.expected.set('SHA256:' + 'A'.repeat(43));
  expect(component.verdict()).toContain('No matching');
  fixture.componentRef.setInput('host', { id: 'a', settings: { address: 'example.org', port: 2222 } });
  expect(component.review()).toBeNull();
});

it('gives revocation precedence and excludes CA keys', async () => {
  const { component, hostTrust } = setup([key, { ...key, kind: 'revoked' }]);
  await component.check();
  expect(component.verdict()).toContain('revoked');
  hostTrust.mockResolvedValue({ address: 'example.org', port: 22, keys: [{ ...key, kind: 'authority' }] });
  await component.check();
  expect(component.verdict()).toContain('No matching');
});

it('requires independent confirmation and rechecks both keys before reporting rotation', async () => {
  const { component, hostTrust } = setup([key]);
  await component.check();
  const next = 'SHA256:' + 'A'.repeat(43);
  component.oldKey.set(fingerprint);
  component.expected.set(next);
  component.evidence.set(fingerprint);
  component.confirmed.set(true);
  component.acceptRotation();
  expect(component.accepted()).toBe(false);
  component.evidence.set(next);
  component.confirmed.set(false);
  component.acceptRotation();
  expect(component.accepted()).toBe(false);
  component.confirmed.set(true);
  component.acceptRotation();
  expect(component.accepted()).toBe(true);
  const updated = { ...key, fingerprint: next };
  hostTrust.mockResolvedValue({ address: 'example.org', port: 22, keys: [key, updated] });
  await component.check();
  expect(component.completed()).toBe(false);
  hostTrust.mockResolvedValue({ address: 'example.org', port: 22, keys: [updated] });
  await component.check();
  expect(component.completed()).toBe(true);
  expect(component.oldKey()).toBe(fingerprint);
});
