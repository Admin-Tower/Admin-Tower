import type { AutomationTargets } from './automation.service';
import type { PackageRun } from './packages/package-updates.service';
import type { RebootRun } from './reboot/reboots.service';

// Rust deserializes this same JSON and verifies the serialized response fields.
const contract = {
  "targets": { "hostIds": ["10000000-0000-4000-8000-000000000001"], "groupIds": [] },
  "run": {
    "id": "10000000-0000-4000-8000-000000000001",
    "targetLabel": "Fixture", "phase": "finished", "active": false, "stopRequested": true,
    "results": [{
      "host": { "id": "10000000-0000-4000-8000-000000000001", "settings": {
        "name": "Fixture", "address": "fixture.invalid", "username": "operator", "port": 22,
        "authentication": { "kind": "keyFile", "filename": "identity" }
      } },
      "state": "unknown", "message": "Review recovery", "logs": "", "plan": null, "rebootRequired": false
    }]
  }
} satisfies { targets: AutomationTargets; run: PackageRun & RebootRun };

it('binds the shared native recovery response to the requested target', () => {
  expect(contract.run.results[0].host.id).toBe(contract.targets.hostIds[0]);
});
