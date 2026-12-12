import { TestBed } from '@angular/core/testing';
import { MaintenanceOutcome } from './maintenance-outcome';

describe('Maintenance outcome', () => {
  it.each([
    ['packages', 'Package versions verified', 'Review a reboot during'],
    ['kernel', 'Kernel packages verified', 'verify the running kernel'],
    ['reboot', 'New boot verified', 'Inspect the remaining reboot request'],
  ])('shows the confirmed step, time and next action for %s', (action, step, next) => {
    const fixture = TestBed.createComponent(MaintenanceOutcome);
    fixture.componentRef.setInput('action', action);
    fixture.componentRef.setInput('result', { state: 'successful', observedAt: 1700000000, rebootRequired: true });
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain(step);
    expect(text).toContain('2023');
    expect(text).toContain(next);
  });

  it('keeps the original release step during lost contact and avoids claiming verification', () => {
    const fixture = TestBed.createComponent(MaintenanceOutcome);
    fixture.componentRef.setInput('action', 'release');
    fixture.componentRef.setInput('releaseStep', 'Installer started');
    fixture.componentRef.setInput('recovery', true);
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Installer started');
    expect(text).toContain('Unavailable');
    expect(text).toContain('Verify the original host');
  });
});
