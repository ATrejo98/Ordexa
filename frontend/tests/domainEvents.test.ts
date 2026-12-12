import test from 'node:test';
import assert from 'node:assert/strict';

import { emitDomainEvent, onDomainEvent } from '../src/lib/state/domainEvents.ts';

test('domainEvents delivers typed events and unsubscribes cleanly', () => {
  const received: Array<{ tab: string }> = [];
  const off = onDomainEvent('orders:navigateTab', (payload) => {
    received.push({ tab: payload.targetTab });
  });

  emitDomainEvent('orders:navigateTab', { targetTab: 'pendientes' });
  emitDomainEvent('orders:navigateTab', { targetTab: 'programadas' });
  assert.deepEqual(received, [{ tab: 'pendientes' }, { tab: 'programadas' }]);

  off();
  emitDomainEvent('orders:navigateTab', { targetTab: 'finalizadas' });
  assert.equal(received.length, 2);
});
