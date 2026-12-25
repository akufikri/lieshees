(function (root, factory) {
  "use strict";
  var api = factory();
  if (typeof module === "object" && module && module.exports) {
    module.exports = api;
  }
  if (typeof globalThis !== "undefined") {
    globalThis.LiesheesDungeon = api;
  } else if (root) {
    root.LiesheesDungeon = api;
  }
})(
  typeof globalThis !== "undefined"
    ? globalThis
    : typeof self !== "undefined"
      ? self
      : this,
  function () {
    "use strict";

    var VARIANTS = [
      { id: "auto", label: "Auto" },
      { id: "braid", label: "Braided tunnels" },
      { id: "rooms", label: "Room network" },
      { id: "cavern", label: "Cavern" },
      { id: "pillars", label: "Pillared hall" },
      { id: "rings", label: "Concentric rings" },
      { id: "spiral", label: "Spiral keep" },
      { id: "lattice", label: "Broken lattice" },
      { id: "snake", label: "Serpentine path" },
    ];
    var CONCRETE = [
      "braid",
      "rooms",
      "cavern",
      "pillars",
      "rings",
      "spiral",
      "lattice",
      "snake",
    ];
    var DIFFICULTIES = ["Easy", "Standard"];
    var DIMS = {
      Easy: { width: 11, height: 7, minPath: 8 },
      Standard: { width: 15, height: 9, minPath: 16 },
    };

    function mix32(value) {
      var x = value >>> 0;
      x ^= x >>> 16;
      x = Math.imul(x, 0x7feb352d);
      x ^= x >>> 15;
      x = Math.imul(x, 0x846ca68b);
      x ^= x >>> 16;
      return x >>> 0;
    }

    function mulberry32(seed) {
      var a = seed >>> 0;
      return function () {
        a = (a + 0x6d2b79f5) >>> 0;
        var t = a;
        t = Math.imul(t ^ (t >>> 15), t | 1);
        t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
        return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
      };
    }

    function randomUint32() {
      try {
        var c = typeof globalThis !== "undefined" ? globalThis.crypto : null;
        if (c && typeof c.getRandomValues === "function") {
          var buffer = new Uint32Array(1);
          c.getRandomValues(buffer);
          return buffer[0] >>> 0;
        }
      } catch (err) {
        // Fall through to the non-crypto source.
      }
      return (
        (Date.now() ^ Math.floor(Math.random() * 0x100000000)) >>> 0
      );
    }

    function shuffle(list, rng) {
      for (var i = list.length - 1; i > 0; i--) {
        var j = Math.floor(rng() * (i + 1));
        var tmp = list[i];
        list[i] = list[j];
        list[j] = tmp;
      }
      return list;
    }

    function emptyGrid(width, height) {
      var grid = [];
      for (var y = 0; y < height; y++) {
        var row = [];
        for (var x = 0; x < width; x++) row.push("#");
        grid.push(row);
      }
      return grid;
    }

    function bfsGrid(grid, width, height, startX, startY) {
      var dist = new Int32Array(width * height);
      dist.fill(-1);
      var queue = [startY * width + startX];
      dist[startY * width + startX] = 0;
      for (var i = 0; i < queue.length; i++) {
        var pos = queue[i];
        var x = pos % width;
        var y = (pos - x) / width;
        var nextDist = dist[pos] + 1;
        if (x > 0) {
          var left = pos - 1;
          if (grid[y][x - 1] === "." && dist[left] === -1) {
            dist[left] = nextDist;
            queue.push(left);
          }
        }
        if (x < width - 1) {
          var right = pos + 1;
          if (grid[y][x + 1] === "." && dist[right] === -1) {
            dist[right] = nextDist;
            queue.push(right);
          }
        }
        if (y > 0) {
          var up = pos - width;
          if (grid[y - 1][x] === "." && dist[up] === -1) {
            dist[up] = nextDist;
            queue.push(up);
          }
        }
        if (y < height - 1) {
          var down = pos + width;
          if (grid[y + 1][x] === "." && dist[down] === -1) {
            dist[down] = nextDist;
            queue.push(down);
          }
        }
      }
      return dist;
    }

    function allFloorsReachable(grid, width, height, startX, startY) {
      var dist = bfsGrid(grid, width, height, startX, startY);
      for (var y = 0; y < height; y++) {
        for (var x = 0; x < width; x++) {
          if (grid[y][x] === "." && dist[y * width + x] === -1) return false;
        }
      }
      return true;
    }

    function finalizeLayout(grid, width, height, start, minPath, twist, seed) {
      if (
        !start ||
        start.x < 1 ||
        start.y < 1 ||
        start.x > width - 2 ||
        start.y > height - 2
      ) {
        return null;
      }

      for (var bx = 0; bx < width; bx++) {
        grid[0][bx] = "#";
        grid[height - 1][bx] = "#";
      }
      for (var by = 0; by < height; by++) {
        grid[by][0] = "#";
        grid[by][width - 1] = "#";
      }
      grid[start.y][start.x] = ".";

      var dist = bfsGrid(grid, width, height, start.x, start.y);

      // Drop isolated floor pockets so every remaining floor cell is reachable.
      for (var y = 1; y < height - 1; y++) {
        for (var x = 1; x < width - 1; x++) {
          if (grid[y][x] === ".") {
            if (dist[y * width + x] < 0) grid[y][x] = "#";
          } else {
            grid[y][x] = "#";
          }
        }
      }

      var exit = null;
      var bestDist = -1;
      for (var ey = 1; ey < height - 1; ey++) {
        for (var ex = 1; ex < width - 1; ex++) {
          var d = dist[ey * width + ex];
          if (d > bestDist) {
            bestDist = d;
            exit = { x: ex, y: ey };
          }
        }
      }
      if (!exit || bestDist < minPath) return null;

      var rune = null;
      if (twist === "rune-gate") {
        var candidates = [];
        for (var ry = 1; ry < height - 1; ry++) {
          for (var rx = 1; rx < width - 1; rx++) {
            if (dist[ry * width + rx] <= 0) continue;
            if (rx === exit.x && ry === exit.y) continue;
            candidates.push({ x: rx, y: ry });
          }
        }
        if (!candidates.length) return null;
        var pickRng = mulberry32(mix32(seed ^ 0x5bd1e995));
        rune = candidates[Math.floor(pickRng() * candidates.length)];
        if (
          !rune ||
          (rune.x === start.x && rune.y === start.y) ||
          (rune.x === exit.x && rune.y === exit.y)
        ) {
          return null;
        }
      }

      var rows = [];
      for (var rowY = 0; rowY < height; rowY++) {
        rows.push(grid[rowY].join(""));
      }
      return {
        width: width,
        height: height,
        rows: rows,
        start: { x: start.x, y: start.y },
        exit: exit,
        rune: rune,
      };
    }

    // 1. Braided recursive-backtracker maze.
    function genBraid(width, height, rng) {
      var grid = emptyGrid(width, height);
      var start = { x: 1, y: 1 };
      var visited = {};
      var stack = [[1, 1]];
      visited[1] = true;
      grid[1][1] = ".";
      var dirs = [
        [2, 0],
        [-2, 0],
        [0, 2],
        [0, -2],
      ];
      while (stack.length) {
        var top = stack[stack.length - 1];
        var cx = top[0];
        var cy = top[1];
        var order = shuffle(dirs.slice(), rng);
        var moved = false;
        for (var i = 0; i < order.length; i++) {
          var dx = order[i][0];
          var dy = order[i][1];
          var nx = cx + dx;
          var ny = cy + dy;
          if (nx < 1 || nx > width - 2 || ny < 1 || ny > height - 2) {
            continue;
          }
          var key = ny * width + nx;
          if (visited[key]) continue;
          grid[cy + (dy >> 1)][cx + (dx >> 1)] = ".";
          grid[ny][nx] = ".";
          visited[key] = true;
          stack.push([nx, ny]);
          moved = true;
          break;
        }
        if (!moved) stack.pop();
      }

      // Braid the perfect maze by knocking through a few walls, creating loops.
      var braidProbability = 0.1 + rng() * 0.1;
      for (var y = 1; y <= height - 2; y++) {
        for (var x = 1; x <= width - 2; x++) {
          if (grid[y][x] !== "#") continue;
          var neighbors = 0;
          if (grid[y][x - 1] === ".") neighbors++;
          if (grid[y][x + 1] === ".") neighbors++;
          if (grid[y - 1][x] === ".") neighbors++;
          if (grid[y + 1][x] === ".") neighbors++;
          if (
            neighbors >= 1 &&
            neighbors <= 2 &&
            rng() < braidProbability
          ) {
            grid[y][x] = ".";
          }
        }
      }
      return { grid: grid, start: start };
    }

    // 2. Rooms connected by L-shaped corridors.
    function genRooms(width, height, rng) {
      var grid = emptyGrid(width, height);
      var rooms = [];
      function overlaps(x, y, rw, rh, gap) {
        for (var i = 0; i < rooms.length; i++) {
          var r = rooms[i];
          if (
            x < r.x + r.w + gap &&
            x + rw + gap > r.x &&
            y < r.y + r.h + gap &&
            y + rh + gap > r.y
          ) {
            return true;
          }
        }
        return false;
      }
      for (var attempt = 0; attempt < 48 && rooms.length < 6; attempt++) {
        var rw = 2 + Math.floor(rng() * 3);
        var rh = 2 + Math.floor(rng() * 2);
        var x;
        var y;
        if (rooms.length === 0) {
          x = 1;
          y = 1;
        } else {
          if (rw > width - 2 || rh > height - 2) continue;
          x = 1 + Math.floor(rng() * (width - rw - 1));
          y = 1 + Math.floor(rng() * (height - rh - 1));
        }
        if (
          x < 1 ||
          y < 1 ||
          x + rw - 1 > width - 2 ||
          y + rh - 1 > height - 2
        ) {
          continue;
        }
        if (rooms.length && overlaps(x, y, rw, rh, 1)) continue;
        rooms.push({ x: x, y: y, w: rw, h: rh });
      }
      if (rooms.length < 2) return null;

      for (var i = 0; i < rooms.length; i++) {
        var room = rooms[i];
        for (var ry = room.y; ry < room.y + room.h; ry++) {
          for (var rx = room.x; rx < room.x + room.w; rx++) {
            grid[ry][rx] = ".";
          }
        }
      }

      function center(r) {
        return {
          x: r.x + Math.floor(r.w / 2),
          y: r.y + Math.floor(r.h / 2),
        };
      }
      function carveCorridor(from, to) {
        var horizontalFirst = rng() < 0.5;
        if (horizontalFirst) {
          var minX = Math.min(from.x, to.x);
          var maxX = Math.max(from.x, to.x);
          for (var x1 = minX; x1 <= maxX; x1++) grid[from.y][x1] = ".";
          var minY = Math.min(from.y, to.y);
          var maxY = Math.max(from.y, to.y);
          for (var y1 = minY; y1 <= maxY; y1++) grid[y1][to.x] = ".";
        } else {
          var minY2 = Math.min(from.y, to.y);
          var maxY2 = Math.max(from.y, to.y);
          for (var y2 = minY2; y2 <= maxY2; y2++) grid[y2][from.x] = ".";
          var minX2 = Math.min(from.x, to.x);
          var maxX2 = Math.max(from.x, to.x);
          for (var x2 = minX2; x2 <= maxX2; x2++) grid[to.y][x2] = ".";
        }
      }

      for (var r = 1; r < rooms.length; r++) {
        carveCorridor(center(rooms[r - 1]), center(rooms[r]));
      }
      var extra = Math.min(2, Math.floor(rooms.length / 2));
      for (var k = 0; k < extra; k++) {
        var a = rooms[Math.floor(rng() * rooms.length)];
        var b = rooms[Math.floor(rng() * rooms.length)];
        if (a === b) continue;
        carveCorridor(center(a), center(b));
      }
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    // 3. Cellular-automata cavern.
    function genCavern(width, height, rng) {
      var grid = emptyGrid(width, height);
      for (var y = 1; y <= height - 2; y++) {
        for (var x = 1; x <= width - 2; x++) {
          grid[y][x] = rng() < 0.56 ? "." : "#";
        }
      }
      grid[1][1] = ".";
      grid[1][2] = ".";
      grid[2][1] = ".";
      for (var iter = 0; iter < 4; iter++) {
        var next = emptyGrid(width, height);
        for (var ny = 1; ny <= height - 2; ny++) {
          for (var nx = 1; nx <= width - 2; nx++) {
            var count = 0;
            for (var oy = -1; oy <= 1; oy++) {
              for (var ox = -1; ox <= 1; ox++) {
                if (ox === 0 && oy === 0) continue;
                if (grid[ny + oy][nx + ox] === ".") count++;
              }
            }
            next[ny][nx] =
              count >= 5 || (count === 4 && grid[ny][nx] === ".")
                ? "."
                : "#";
          }
        }
        next[1][1] = ".";
        next[1][2] = ".";
        next[2][1] = ".";
        grid = next;
      }
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    // 4. Pillared hall: an open hall broken up by seeded pillars.
    function genPillars(width, height, rng) {
      var grid = emptyGrid(width, height);
      var farX = width - 2;
      var farY = height - 2;
      for (var y = 1; y <= height - 2; y++) {
        for (var x = 1; x <= width - 2; x++) {
          if ((x === 1 && y === 1) || (x === farX && y === farY)) continue;
          if (Math.abs(x - 1) + Math.abs(y - 1) <= 1) continue;
          if (Math.abs(x - farX) + Math.abs(y - farY) <= 1) continue;
          var pillar;
          if (x % 2 === 0 && y % 2 === 0) {
            pillar = rng() < 0.75;
          } else if ((x % 2 === 0) !== (y % 2 === 0)) {
            pillar = rng() < 0.1;
          } else {
            pillar = rng() < 0.05;
          }
          grid[y][x] = pillar ? "#" : ".";
        }
      }
      grid[1][1] = ".";
      grid[farY][farX] = ".";
      var dist = bfsGrid(grid, width, height, 1, 1);
      if (dist[farY * width + farX] < 0) return null;
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    // 5. Concentric rings with a wall ring pierced by seeded doors.
    function genRings(width, height, rng) {
      var grid = emptyGrid(width, height);
      var doorCandidates = [];
      function ringAt(x, y) {
        return Math.min(x, y, width - 1 - x, height - 1 - y);
      }
      for (var y = 1; y <= height - 2; y++) {
        for (var x = 1; x <= width - 2; x++) {
          var d = ringAt(x, y);
          if (d === 2) {
            grid[y][x] = "#";
            var touchesInner = false;
            var touchesOuter = false;
            var around = [
              [x - 1, y],
              [x + 1, y],
              [x, y - 1],
              [x, y + 1],
            ];
            for (var i = 0; i < around.length; i++) {
              var nx = around[i][0];
              var ny = around[i][1];
              if (nx < 0 || ny < 0 || nx >= width || ny >= height) continue;
              var nd = ringAt(nx, ny);
              if (nd >= 3) touchesInner = true;
              if (nd === 1) touchesOuter = true;
            }
            if (touchesInner && touchesOuter) doorCandidates.push([x, y]);
          } else {
            grid[y][x] = ".";
          }
        }
      }
      if (!doorCandidates.length) return null;
      shuffle(doorCandidates, rng);
      var doorCount = Math.min(
        2 + Math.floor(rng() * 2),
        doorCandidates.length,
      );
      for (var k = 0; k < doorCount; k++) {
        grid[doorCandidates[k][1]][doorCandidates[k][0]] = ".";
      }
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    // 6. Spiral keep: one long winding corridor with seeded orientation/alcoves.
    function genSpiral(width, height, rng, seed) {
      var base = emptyGrid(width, height);
      var x = 1;
      var y = 1;
      base[y][x] = ".";
      var l = 1;
      var t = 1;
      var r = width - 2;
      var b = height - 2;
      while (true) {
        while (x < r) {
          x++;
          base[y][x] = ".";
        }
        if (y >= b) break;
        while (y < b) {
          y++;
          base[y][x] = ".";
        }
        while (x > l) {
          x--;
          base[y][x] = ".";
        }
        var nextTop = t + 2;
        if (y <= nextTop) break;
        while (y > nextTop) {
          y--;
          base[y][x] = ".";
        }
        l += 2;
        t += 2;
        r -= 2;
        b -= 2;
        if (l > r || t > b) break;
      }

      var flipX = (mix32(seed ^ 0x1a2b3c4d) & 1) === 1;
      var flipY = (mix32(seed ^ 0x5e6f7a8b) & 1) === 1;
      var grid = emptyGrid(width, height);
      for (var yy = 1; yy <= height - 2; yy++) {
        for (var xx = 1; xx <= width - 2; xx++) {
          if (base[yy][xx] !== ".") continue;
          var tx = flipX ? width - 1 - xx : xx;
          var ty = flipY ? height - 1 - yy : yy;
          grid[ty][tx] = ".";
        }
      }
      var start = { x: flipX ? width - 2 : 1, y: flipY ? height - 2 : 1 };

      // Seeded dead-end alcoves add variety without creating shortcuts.
      var remaining = 3 + Math.floor(rng() * 5);
      var tries = remaining * 5;
      for (var attempt = 0; attempt < tries && remaining > 0; attempt++) {
        var ax = 1 + Math.floor(rng() * (width - 2));
        var ay = 1 + Math.floor(rng() * (height - 2));
        if (grid[ay][ax] !== "#") continue;
        var touches = 0;
        if (grid[ay][ax - 1] === ".") touches++;
        if (grid[ay][ax + 1] === ".") touches++;
        if (grid[ay - 1][ax] === ".") touches++;
        if (grid[ay + 1][ax] === ".") touches++;
        if (touches === 1) {
          grid[ay][ax] = ".";
          remaining--;
        }
      }
      return { grid: grid, start: start };
    }

    // 7. Broken lattice: lattice corridors with seeded edges removed while
    // the remaining floor stays connected.
    function genLattice(width, height, rng) {
      var grid = emptyGrid(width, height);
      var nodesX = [];
      var nodesY = [];
      for (var ny = 1; ny <= height - 2; ny += 2) nodesY.push(ny);
      for (var nx = 1; nx <= width - 2; nx += 2) nodesX.push(nx);
      for (var a = 0; a < nodesY.length; a++) {
        for (var b = 0; b < nodesX.length; b++) {
          grid[nodesY[a]][nodesX[b]] = ".";
        }
      }
      var edges = [];
      for (var ey = 1; ey <= height - 2; ey += 2) {
        for (var ex = 1; ex <= width - 4; ex += 2) {
          edges.push({ x: ex + 1, y: ey });
        }
      }
      for (var vx = 1; vx <= width - 2; vx += 2) {
        for (var vy = 1; vy <= height - 4; vy += 2) {
          edges.push({ x: vx, y: vy + 1 });
        }
      }
      for (var e = 0; e < edges.length; e++) {
        grid[edges[e].y][edges[e].x] = ".";
      }
      shuffle(edges, rng);
      var breakProbability = 0.25 + rng() * 0.15;
      for (var i = 0; i < edges.length; i++) {
        var edge = edges[i];
        if (rng() >= breakProbability) continue;
        grid[edge.y][edge.x] = "#";
        if (!allFloorsReachable(grid, width, height, 1, 1)) {
          grid[edge.y][edge.x] = ".";
        }
      }
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    // 8. Serpentine path: full rows/columns joined by seeded rungs.
    function genSnake(width, height, rng, seed) {
      var base = emptyGrid(width, height);
      var horizontal = (mix32(seed ^ 0x1234abcd) & 1) === 0;
      var x;
      var y;
      if (horizontal) {
        for (y = 1; y <= height - 2; y += 2) {
          for (x = 1; x <= width - 2; x++) base[y][x] = ".";
        }
        for (y = 2; y <= height - 2; y += 2) {
          var rungX = 1 + Math.floor(rng() * (width - 2));
          base[y][rungX] = ".";
        }
      } else {
        for (x = 1; x <= width - 2; x += 2) {
          for (y = 1; y <= height - 2; y++) base[y][x] = ".";
        }
        for (x = 2; x <= width - 2; x += 2) {
          var rungY = 1 + Math.floor(rng() * (height - 2));
          base[rungY][x] = ".";
        }
      }
      var flipX = (mix32(seed ^ 0x2345bcde) & 1) === 1;
      var flipY = (mix32(seed ^ 0x3456cdef) & 1) === 1;
      var grid = emptyGrid(width, height);
      for (var yy = 1; yy <= height - 2; yy++) {
        for (var xx = 1; xx <= width - 2; xx++) {
          if (base[yy][xx] !== ".") continue;
          var tx = flipX ? width - 1 - xx : xx;
          var ty = flipY ? height - 1 - yy : yy;
          grid[ty][tx] = ".";
        }
      }
      return {
        grid: grid,
        start: { x: flipX ? width - 2 : 1, y: flipY ? height - 2 : 1 },
      };
    }

    function genSnakeClassic(width, height) {
      var grid = emptyGrid(width, height);
      for (var y = 1; y <= height - 2; y += 2) {
        for (var x = 1; x <= width - 2; x++) grid[y][x] = ".";
        if (y + 2 <= height - 2) {
          var cx = ((y - 1) / 2) % 2 === 0 ? width - 2 : 1;
          grid[y + 1][cx] = ".";
        }
      }
      return { grid: grid, start: { x: 1, y: 1 } };
    }

    var GENERATORS = {
      braid: genBraid,
      rooms: genRooms,
      cavern: genCavern,
      pillars: genPillars,
      rings: genRings,
      spiral: genSpiral,
      lattice: genLattice,
      snake: genSnake,
    };

    function buildLayout(variant, seed, difficulty, twist) {
      var spec = DIMS[difficulty];
      var generator = GENERATORS[variant];
      var variantIndex = CONCRETE.indexOf(variant);
      var maxAttempts = 240;
      for (var attempt = 0; attempt < maxAttempts; attempt++) {
        var attemptSeed = mix32(
          (seed ^ Math.imul(attempt + 1, 0x9e3779b1)) ^
            Math.imul(variantIndex + 1, 0x85ebca6b),
        );
        var rng = mulberry32(attemptSeed);
        var raw = generator(spec.width, spec.height, rng, seed);
        if (!raw) continue;
        var layout = finalizeLayout(
          raw.grid,
          spec.width,
          spec.height,
          raw.start,
          spec.minPath,
          twist,
          seed,
        );
        if (layout) return layout;
      }
      var fallbackSeed = mix32(seed ^ 0xabcdef01);
      var fallbackRaw = genSnakeClassic(spec.width, spec.height);
      var fallback = finalizeLayout(
        fallbackRaw.grid,
        spec.width,
        spec.height,
        fallbackRaw.start,
        spec.minPath,
        twist,
        seed,
      );
      if (fallback) return fallback;
      // The classic serpentine layout always satisfies the minimum path, so
      // this point is unreachable for the supported dimensions.
      throw new Error("LiesheesDungeon: could not build a valid layout");
    }

    function create(options) {
      var opts = options || {};
      var seed;
      if (opts.seed === undefined || opts.seed === null) {
        seed = randomUint32();
      } else {
        var numericSeed = Number(opts.seed);
        seed = Number.isFinite(numericSeed)
          ? Math.trunc(numericSeed) >>> 0
          : randomUint32();
      }
      var difficulty =
        opts.difficulty === "Standard" ? "Standard" : "Easy";
      var requestedVariant =
        typeof opts.variant === "string" &&
        CONCRETE.indexOf(opts.variant) >= 0
          ? opts.variant
          : "auto";
      var variant =
        requestedVariant === "auto"
          ? CONCRETE[seed % CONCRETE.length]
          : requestedVariant;
      var twist =
        difficulty === "Standard" &&
        mix32(seed ^ 0x6d2b79f5) % 100 < 40
          ? "rune-gate"
          : "none";
      var layout = buildLayout(variant, seed, difficulty, twist);
      return {
        seed: seed,
        difficulty: difficulty,
        requestedVariant: requestedVariant,
        variant: variant,
        width: layout.width,
        height: layout.height,
        rows: layout.rows,
        start: { x: layout.start.x, y: layout.start.y },
        exit: { x: layout.exit.x, y: layout.exit.y },
        twist: twist,
        rune: layout.rune
          ? { x: layout.rune.x, y: layout.rune.y }
          : null,
      };
    }

    function begin(dungeon) {
      return {
        x: dungeon.start.x,
        y: dungeon.start.y,
        runeCollected: dungeon.twist !== "rune-gate",
        completed: false,
      };
    }

    function step(dungeon, play, dx, dy) {
      var state = {
        x: play.x,
        y: play.y,
        runeCollected: !!play.runeCollected,
        completed: !!play.completed,
        blocked: false,
        event: "moved",
      };
      if (play.completed) {
        state.blocked = true;
        state.event = "completed";
        return state;
      }
      var nextX = play.x + (Number(dx) || 0);
      var nextY = play.y + (Number(dy) || 0);
      var wall =
        nextX < 0 ||
        nextY < 0 ||
        nextX >= dungeon.width ||
        nextY >= dungeon.height ||
        dungeon.rows[nextY][nextX] === "#";
      if (wall) {
        state.blocked = true;
        state.event = "wall";
        return state;
      }
      if (
        nextX === dungeon.exit.x &&
        nextY === dungeon.exit.y &&
        dungeon.twist === "rune-gate" &&
        !play.runeCollected
      ) {
        state.blocked = true;
        state.event = "gate_locked";
        return state;
      }
      state.x = nextX;
      state.y = nextY;
      var hitRune =
        dungeon.twist === "rune-gate" &&
        dungeon.rune &&
        nextX === dungeon.rune.x &&
        nextY === dungeon.rune.y &&
        !play.runeCollected;
      if (hitRune) {
        state.runeCollected = true;
        state.event = "rune_collected";
      } else if (nextX === dungeon.exit.x && nextY === dungeon.exit.y) {
        state.completed = true;
        state.event = "completed";
      }
      return state;
    }

    var api = {
      variants: VARIANTS,
      difficulties: DIFFICULTIES,
      create: create,
      begin: begin,
      step: step,
    };
    return api;
  },
);
