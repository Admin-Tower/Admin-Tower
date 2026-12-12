import { updateCapacity } from './capacity-history';
import { HostOverview } from '../hosts/hosts.service';

function sample(collectedAt: number, device = 'sda1', mount = '/media/my disk'): HostOverview {
  return { collectedAt, elevated: false, supported: true, sections: [
    { id: 'storage', status: 'ok', truncated: false, output: '/dev/' + device + ' ext4 100G 28G 72G 28% ' + mount },
  ] };
}

it('records only selected mounts, pauses on missing paths and separates new devices', () => {
  const mount = '/media/my disk';
  expect(updateCapacity({}, sample(1))).toEqual({});
  let history = updateCapacity({}, sample(1), mount);
  history = updateCapacity(history, sample(2));
  expect(history[mount].samples.map(item => item.at)).toEqual([1, 2]);
  history = updateCapacity(history, sample(3, 'sda1', '/moved'));
  expect(history[mount].status).toContain('missing');
  history = updateCapacity(history, sample(4, 'sdb1'));
  expect(history[mount].samples).toEqual([{ at: 4, used: '28G', total: '100G', available: '72G', percent: 28 }]);
  expect(history[mount].status).toContain('changed');
  expect(updateCapacity(history, sample(5), mount)).toEqual({});
});

it('bounds history and skips partial observations', () => {
  const mount = '/media/my disk';
  let history = updateCapacity({}, sample(1), mount);
  for (let i = 2; i < 55; i++) history = updateCapacity(history, sample(i));
  const partial = sample(55);
  partial.sections[0].truncated = true;
  history = updateCapacity(history, partial);
  expect(history[mount].samples).toHaveLength(48);
  expect(history[mount].samples[47].at).toBe(54);
});
