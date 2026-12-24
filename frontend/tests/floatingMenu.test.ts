import test from 'node:test';
import assert from 'node:assert/strict';

import {
  computeFloatingMenuLayout,
  isWidthStableResize,
  shouldIgnoreScrollClose,
} from '../src/lib/floatingMenu.ts';

test('computeFloatingMenuLayout clamps to mobile visualViewport above keyboard and flips upward when needed', () => {
  const layoutDown = computeFloatingMenuLayout(
    { left: 16, top: 140, bottom: 178, width: 358 },
    { width: 390, height: 440, offsetTop: 0, windowInnerHeight: 844 },
    { minWidth: 250, maxPanelHeight: 300, hasSearch: true, preferredMinSpaceBelow: 220 }
  );

  assert.equal(layoutDown.openUpward, false);
  assert.match(layoutDown.style, /left:16px;/);
  assert.match(layoutDown.style, /top:182px;/);
  assert.match(layoutDown.style, /width:358px;/);
  assert.match(layoutDown.style, /max-height:254px;/);
  assert.equal(layoutDown.listMaxHeight, 194);

  // When trigger is near keyboard top, it flips upward instead of clipping behind keyboard
  const layoutUp = computeFloatingMenuLayout(
    { left: 260, top: 380, bottom: 416, width: 120 },
    { width: 390, height: 440, offsetTop: 0, windowInnerHeight: 844 },
    { minWidth: 220, maxPanelHeight: 310, hasSearch: false, preferredMinSpaceBelow: 165 }
  );

  assert.equal(layoutUp.openUpward, true);
  assert.match(layoutUp.style, /left:162px;/);
  assert.match(layoutUp.style, /bottom:468px;/);
  assert.match(layoutUp.style, /width:220px;/);
  assert.match(layoutUp.style, /max-height:310px;/);
});

test('isWidthStableResize and shouldIgnoreScrollClose protect mobile soft-keyboard interactions', () => {
  assert.equal(isWidthStableResize(390, 390), true);
  assert.equal(isWidthStableResize(390, 392), true);
  assert.equal(isWidthStableResize(390, 844), false);

  assert.equal(
    shouldIgnoreScrollClose({
      isWithinMenu: true,
      openedAgoMs: 5000,
      searchFocused: false,
      isCoarsePointer: false,
    }),
    true
  );

  assert.equal(
    shouldIgnoreScrollClose({
      isWithinMenu: false,
      openedAgoMs: 2500,
      searchFocused: true,
      isCoarsePointer: false,
    }),
    true
  );

  assert.equal(
    shouldIgnoreScrollClose({
      isWithinMenu: false,
      openedAgoMs: 120,
      searchFocused: false,
      isCoarsePointer: false,
    }),
    true
  );

  assert.equal(
    shouldIgnoreScrollClose({
      isWithinMenu: false,
      openedAgoMs: 1500,
      searchFocused: false,
      isCoarsePointer: true,
    }),
    true
  );

  assert.equal(
    shouldIgnoreScrollClose({
      isWithinMenu: false,
      openedAgoMs: 1500,
      searchFocused: false,
      isCoarsePointer: false,
    }),
    false
  );
});
