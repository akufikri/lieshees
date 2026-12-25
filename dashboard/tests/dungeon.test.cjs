'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const LiesheesDungeon = require('../public/assets/js/dungeon.js');

const concreteVariants = ['braid', 'rooms', 'cavern', 'pillars', 'rings', 'spiral', 'lattice', 'snake'];
const expectedVariants = ['auto', ...concreteVariants];
const directions = [
  [1, 0], [-1, 0], [0, 1], [0, -1],
];

function inspectDungeon(dungeon, difficulty) {
  const expected = difficulty === 'Easy' ? { width: 11, height: 7, minPath: 8 } : { width: 15, height: 9, minPath: 16 };
  assert.equal(dungeon.width, expected.width);
  assert.equal(dungeon.height, expected.height);
  assert.equal(dungeon.rows.length, expected.height);
  for (const row of dungeon.rows) {
    assert.equal(row.length, expected.width);
    assert.match(row, /^[#.]+$/);
    assert.equal(row[0], '#');
    assert.equal(row.at(-1), '#');
  }
  assert.equal(dungeon.rows[0], '#'.repeat(expected.width));
  assert.equal(dungeon.rows.at(-1), '#'.repeat(expected.width));

  const inside = ({ x, y }) => Number.isInteger(x) && Number.isInteger(y) && x >= 0 && y >= 0 && x < expected.width && y < expected.height;
  const floor = ({ x, y }) => inside({ x, y }) && dungeon.rows[y][x] === '.';
  assert.ok(inside(dungeon.start));
  assert.ok(inside(dungeon.exit));
  assert.ok(floor(dungeon.start));
  assert.ok(floor(dungeon.exit));
  assert.notDeepEqual(dungeon.start, dungeon.exit);

  const key = ({ x, y }) => `${x},${y}`;
  const queue = [dungeon.start];
  const distance = new Map([[key(dungeon.start), 0]]);
  for (let i = 0; i < queue.length; i++) {
    const point = queue[i];
    for (const [dx, dy] of directions) {
      const next = { x: point.x + dx, y: point.y + dy };
      if (floor(next) && !distance.has(key(next))) {
        distance.set(key(next), distance.get(key(point)) + 1);
        queue.push(next);
      }
    }
  }
  const allFloorCount = dungeon.rows.reduce((sum, row) => sum + [...row].filter(cell => cell === '.').length, 0);
  assert.equal(distance.size, allFloorCount, 'every floor cell must be connected to start');
  assert.ok(distance.has(key(dungeon.exit)), 'exit must be reachable');
  assert.ok(distance.get(key(dungeon.exit)) >= expected.minPath, `shortest path must be at least ${expected.minPath}`);

  if (dungeon.twist === 'rune-gate') {
    assert.ok(dungeon.rune);
    assert.ok(inside(dungeon.rune));
    assert.ok(floor(dungeon.rune));
    assert.notDeepEqual(dungeon.rune, dungeon.start);
    assert.notDeepEqual(dungeon.rune, dungeon.exit);
    assert.ok(distance.has(key(dungeon.rune)), 'rune must be reachable');
  } else {
    assert.equal(dungeon.twist, 'none');
    assert.equal(dungeon.rune, null);
  }
}

function pathTo(dungeon, target) {
  const key = ({ x, y }) => `${x},${y}`;
  const queue = [dungeon.start];
  const previous = new Map([[key(dungeon.start), null]]);
  for (let i = 0; i < queue.length; i++) {
    const point = queue[i];
    if (point.x === target.x && point.y === target.y) break;
    for (const [dx, dy] of directions) {
      const next = { x: point.x + dx, y: point.y + dy };
      const k = key(next);
      if (next.x >= 0 && next.y >= 0 && next.x < dungeon.width && next.y < dungeon.height && dungeon.rows[next.y][next.x] === '.' && !previous.has(k)) {
        previous.set(k, key(point));
        queue.push(next);
      }
    }
  }
  const out = [];
  let cursor = key(target);
  assert.ok(previous.has(cursor), `no path to ${cursor}`);
  while (previous.get(cursor) !== null) {
    out.push(cursor.split(',').map(Number));
    cursor = previous.get(cursor);
  }
  return out.reverse();
}

function moveAlong(dungeon, initial, points) {
  let play = initial;
  for (const [x, y] of points) {
    const dx = x - play.x;
    const dy = y - play.y;
    play = LiesheesDungeon.step(dungeon, play, dx, dy);
  }
  return play;
}

test('exports exact variants, difficulties, and dungeon operations', () => {
  assert.deepEqual(Object.keys(LiesheesDungeon).sort(), ['begin', 'create', 'difficulties', 'step', 'variants'].sort());
  assert.deepEqual(LiesheesDungeon.variants.map(({ id }) => id), expectedVariants);
  assert.ok(LiesheesDungeon.variants.every(item => Object.keys(item).sort().join(',') === 'id,label' && typeof item.label === 'string'));
  assert.deepEqual(LiesheesDungeon.difficulties, ['Easy', 'Standard']);
  for (const name of ['create', 'begin', 'step']) assert.equal(typeof LiesheesDungeon[name], 'function');
});

test('generated maps preserve dimensions, connectivity, and path length across seeds and variants', () => {
  for (let seed = 0; seed <= 250; seed++) {
    for (const difficulty of ['Easy', 'Standard']) {
      for (const variant of expectedVariants) {
        const dungeon = LiesheesDungeon.create({ seed, difficulty, variant });
        assert.equal(dungeon.seed, seed);
        assert.equal(dungeon.difficulty, difficulty);
        assert.equal(dungeon.requestedVariant, variant);
        inspectDungeon(dungeon, difficulty);
      }
    }
  }
});

test('auto selects every concrete variant deterministically', () => {
  const seen = new Set();
  for (let seed = 1; seed <= 400; seed++) {
    const dungeon = LiesheesDungeon.create({ seed, difficulty: 'Standard', variant: 'auto' });
    assert.ok(concreteVariants.includes(dungeon.variant));
    seen.add(dungeon.variant);
  }
  assert.deepEqual([...seen].sort(), [...concreteVariants].sort());
});

test('creation is deterministic and honors explicit concrete variants', () => {
  for (const seed of [0, 1, 17, 123456]) {
    for (const difficulty of ['Easy', 'Standard']) {
      for (const variant of expectedVariants) {
        assert.deepEqual(
          LiesheesDungeon.create({ seed, difficulty, variant }),
          LiesheesDungeon.create({ seed, difficulty, variant }),
        );
      }
    }
  }
  for (const variant of concreteVariants) {
    assert.equal(LiesheesDungeon.create({ seed: 0, difficulty: 'Standard', variant }).variant, variant);
  }
});

test('twist and rune invariants hold across generated maps', () => {
  let gateCount = 0;
  for (let seed = 0; seed < 400; seed++) {
    const easy = LiesheesDungeon.create({ seed, difficulty: 'Easy', variant: expectedVariants[seed % expectedVariants.length] });
    assert.equal(easy.twist, 'none');
    assert.equal(easy.rune, null);
    const standard = LiesheesDungeon.create({ seed, difficulty: 'Standard', variant: expectedVariants[seed % expectedVariants.length] });
    if (standard.twist === 'rune-gate') gateCount++;
    inspectDungeon(standard, 'Standard');
  }
  assert.ok(gateCount > 0, 'at least one Standard seed should have a rune gate');
});

test('begin and step preserve purity and implement movement, gate, rune, and completion events', () => {
  const plain = LiesheesDungeon.create({ seed: 0, difficulty: 'Easy', variant: 'braid' });
  const snapshot = structuredClone(plain);
  let play = LiesheesDungeon.begin(plain);
  assert.deepEqual(plain, snapshot);
  assert.deepEqual(play, { x: plain.start.x, y: plain.start.y, runeCollected: true, completed: false });

  const wallDirection = directions.find(([dx, dy]) => plain.rows[play.y + dy]?.[play.x + dx] === '#');
  assert.ok(wallDirection, 'start should have an adjacent wall');
  const beforeWall = structuredClone(play);
  let result = LiesheesDungeon.step(plain, play, ...wallDirection);
  assert.deepEqual(play, beforeWall);
  assert.deepEqual({ x: result.x, y: result.y, runeCollected: result.runeCollected, completed: result.completed }, beforeWall);
  assert.equal(result.blocked, true);
  assert.equal(result.event, 'wall');

  const exitPath = pathTo(plain, plain.exit);
  const first = exitPath[0];
  result = LiesheesDungeon.step(plain, play, first[0] - play.x, first[1] - play.y);
  assert.deepEqual({ x: result.x, y: result.y, runeCollected: result.runeCollected, completed: result.completed }, { x: first[0], y: first[1], runeCollected: true, completed: false });
  assert.equal(result.blocked, false);
  assert.equal(result.event, 'moved');
  play = moveAlong(plain, LiesheesDungeon.begin(plain), exitPath);
  assert.equal(play.completed, true);
  assert.equal(play.event, 'completed');
  const done = structuredClone(play);
  result = LiesheesDungeon.step(plain, play, 0, 0);
  assert.deepEqual({ x: result.x, y: result.y, runeCollected: result.runeCollected, completed: result.completed }, { x: done.x, y: done.y, runeCollected: done.runeCollected, completed: true });
  assert.equal(result.blocked, true);
  assert.equal(result.event, 'completed');

  let gated;
  for (let seed = 0; seed < 2000 && !gated; seed++) {
    const candidate = LiesheesDungeon.create({ seed, difficulty: 'Standard', variant: 'auto' });
    if (candidate.twist === 'rune-gate') gated = candidate;
  }
  assert.ok(gated, 'search should find a rune-gate dungeon');
  const callerState = moveAlong(gated, LiesheesDungeon.begin(gated), pathTo(gated, gated.exit).slice(0, -1));
  const callerSnapshot = structuredClone(callerState);
  const gateMove = { x: gated.exit.x, y: gated.exit.y };
  result = LiesheesDungeon.step(gated, callerState, gateMove.x - callerState.x, gateMove.y - callerState.y);
  assert.equal(result.event, 'gate_locked');
  assert.equal(result.blocked, true);
  assert.deepEqual(
    { x: result.x, y: result.y, runeCollected: result.runeCollected, completed: result.completed },
    { x: callerSnapshot.x, y: callerSnapshot.y, runeCollected: callerSnapshot.runeCollected, completed: callerSnapshot.completed },
  );
  assert.deepEqual(callerState, callerSnapshot);

  const runePath = pathTo(gated, gated.rune);
  let state = LiesheesDungeon.begin(gated);
  const runeCellIndex = runePath.findIndex(({ 0: x, 1: y }) => x === gated.rune.x && y === gated.rune.y);
  assert.ok(runeCellIndex >= 0);
  state = moveAlong(gated, state, runePath.slice(0, runeCellIndex + 1));
  assert.equal(state.runeCollected, true);
  assert.equal(state.event, 'rune_collected');
  assert.equal(state.completed, false);
  state = moveAlong(gated, state, pathTo(gated, gated.exit).slice(
    pathTo(gated, gated.exit).findIndex(([x, y]) => x === state.x && y === state.y) + 1,
  ));
  assert.equal(state.x, gated.exit.x);
  assert.equal(state.y, gated.exit.y);
  assert.equal(state.completed, true);
  assert.equal(state.event, 'completed');
  const afterDone = LiesheesDungeon.step(gated, state, 1, 0);
  assert.equal(afterDone.event, 'completed');
  assert.equal(afterDone.blocked, true);

  assert.deepEqual(callerState, callerSnapshot);
  assert.deepEqual(gated, LiesheesDungeon.create({ seed: gated.seed, difficulty: gated.difficulty, variant: gated.requestedVariant }));
});

test('bounded randomized walks never leave traversable map cells or bypass a rune gate', () => {
  let randomState = 0x51e5;
  const random = max => {
    randomState = (randomState * 1664525 + 1013904223) >>> 0;
    return randomState % max;
  };
  for (const seed of [0, 2, 19, 101, 399]) {
    for (const variant of ['auto', ...concreteVariants.slice(0, 3)]) {
      const dungeon = LiesheesDungeon.create({ seed, difficulty: 'Standard', variant });
      let play = LiesheesDungeon.begin(dungeon);
      for (let turn = 0; turn < 250; turn++) {
        const [dx, dy] = directions[random(directions.length)];
        const prior = { x: play.x, y: play.y, runeCollected: play.runeCollected, completed: play.completed };
        const next = LiesheesDungeon.step(dungeon, play, dx, dy);
        assert.ok(next.x >= 0 && next.y >= 0 && next.x < dungeon.width && next.y < dungeon.height);
        assert.equal(dungeon.rows[next.y][next.x], '.');
        if (dungeon.twist === 'rune-gate' && !prior.runeCollected && next.x === dungeon.exit.x && next.y === dungeon.exit.y) {
          assert.equal(next.event, 'gate_locked');
          assert.deepEqual({ x: next.x, y: next.y, runeCollected: next.runeCollected, completed: next.completed }, prior);
        }
        if (next.event === 'wall' || next.event === 'gate_locked' || prior.completed) {
          assert.deepEqual({ x: next.x, y: next.y, runeCollected: next.runeCollected, completed: next.completed }, prior);
        }
        play = next;
      }
    }
  }
});
