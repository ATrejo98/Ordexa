import test from 'node:test';
import assert from 'node:assert/strict';

import {
  broadcastCrossTabDomainEvent,
  emitDomainEvent,
  onDomainEvent,
  subscribeCrossTabDomainEvents,
} from '../src/lib/state/domainEvents.ts';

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

  let restoredFlags: unknown = null;
  const offRestore = onDomainEvent('backup:restored', (payload) => {
    restoredFlags = payload;
  });
  emitDomainEvent('backup:restored', {
    restoreConfig: true,
    restoreUsers: false,
    restoreOrders: true,
    restoreChecklists: true,
  });
  assert.deepEqual(restoredFlags, {
    restoreConfig: true,
    restoreUsers: false,
    restoreOrders: true,
    restoreChecklists: true,
  });
  offRestore();
});

test('cross-tab domain sync filters own tabId and delivers foreign BroadcastChannel & storage events', () => {
  const g = globalThis as any;
  const prevWindow = g.window;
  const prevBc = g.BroadcastChannel;
  const prevLs = g.localStorage;

  const channels: Array<{ name: string; onmessage: ((ev: { data: unknown }) => void) | null; closed: boolean; posted: unknown[] }> = [];
  class MockBroadcastChannel {
    name: string;
    onmessage: ((ev: { data: unknown }) => void) | null = null;
    closed = false;
    posted: unknown[] = [];
    constructor(name: string) {
      this.name = name;
      channels.push(this);
    }
    postMessage(data: unknown) {
      this.posted.push(data);
    }
    close() {
      this.closed = true;
    }
  }

  const windowListeners = new Map<string, Set<(ev: any) => void>>();
  const lsStore = new Map<string, string>();
  g.window = {
    addEventListener(type: string, fn: (ev: any) => void) {
      if (!windowListeners.has(type)) windowListeners.set(type, new Set());
      windowListeners.get(type)!.add(fn);
    },
    removeEventListener(type: string, fn: (ev: any) => void) {
      windowListeners.get(type)?.delete(fn);
    },
  };
  g.BroadcastChannel = MockBroadcastChannel;
  g.localStorage = {
    setItem(k: string, v: string) {
      lsStore.set(k, v);
    },
    getItem(k: string) {
      return lsStore.get(k) ?? null;
    },
  };

  try {
    const received: Array<{ event: string; payload: unknown; userId?: string | null }> = [];
    const unsubscribe = subscribeCrossTabDomainEvents((msg) => {
      received.push(msg);
    });

    // Self-tab broadcast should capture tabId on posted envelope and be ignored when echoed locally
    broadcastCrossTabDomainEvent('checklists:reload', undefined, 'user-1');
    const senderChannel = channels.find((c) => c.posted.length > 0);
    assert.ok(senderChannel);
    const selfEnvelope = senderChannel!.posted[0] as Record<string, unknown>;
    assert.equal(selfEnvelope.event, 'checklists:reload');
    assert.equal(selfEnvelope.userId, 'user-1');

    const subscriberChannel = channels[0];
    subscriberChannel.onmessage?.({ data: selfEnvelope });
    assert.equal(received.length, 0);

    // Foreign-tab BroadcastChannel message is delivered
    subscriberChannel.onmessage?.({
      data: {
        event: 'accessControl:reload',
        payload: null,
        tabId: 'foreign-tab-999',
        userId: 'user-1',
        ts: Date.now(),
      },
    });
    assert.equal(received.length, 1);
    assert.equal(received[0].event, 'accessControl:reload');
    assert.equal(received[0].userId, 'user-1');

    // Storage fallback for malformed & valid foreign event
    for (const fn of windowListeners.get('storage') ?? []) {
      fn({ key: 'jantrar-domain-sync', newValue: '{broken-json' });
      fn({
        key: 'jantrar-domain-sync',
        newValue: JSON.stringify({
          event: 'backup:restored',
          payload: { restoreConfig: true, restoreUsers: true, restoreOrders: false, restoreChecklists: true },
          tabId: 'foreign-tab-777',
          userId: 'user-2',
          ts: Date.now(),
        }),
      });
    }
    assert.equal(received.length, 2);
    assert.equal(received[1].event, 'backup:restored');
    assert.equal(received[1].userId, 'user-2');

    unsubscribe();
    assert.equal(subscriberChannel.closed, true);
    assert.equal(windowListeners.get('storage')?.size ?? 0, 0);
  } finally {
    g.window = prevWindow;
    g.BroadcastChannel = prevBc;
    g.localStorage = prevLs;
  }
});
