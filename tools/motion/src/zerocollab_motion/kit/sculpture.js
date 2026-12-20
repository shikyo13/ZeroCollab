/* Portable studio-lit geometry. A software depth buffer makes a seek independent of
   browser GPU capabilities, previous frames, and the order of overlapping loops. */
(() => {
  const tau = 2 * Math.PI;
  const sections = 150, sides = 24;
  const unit = a => {
    const length = Math.hypot(...a);
    return a.map(v => v / length);
  };
  const cross = (u, v) => [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];

  function center(t, form) {
    if (form === 'orbit') return [1.12 * Math.cos(t), .96 * Math.sin(t), .34 * Math.sin(2 * t)];
    const radius = .87 + .37 * Math.cos(3 * t);
    return [radius * Math.cos(2 * t), radius * Math.sin(2 * t), .50 * Math.sin(3 * t)];
  }

  const meshes = new Map();
  function mesh(form) {
    if (meshes.has(form)) return meshes.get(form);
    const vertices = [], normals = [], triangles = [];
    for (let i = 0; i < sections; i++) {
      const t = i * tau / sections, c = center(t, form);
      const before = center(t - .001, form), after = center(t + .001, form);
      const tangent = unit(after.map((v, k) => v - before[k]));
      const side = unit(cross(tangent, [0, 0, 1])), up = cross(side, tangent);
      for (let j = 0; j < sides; j++) {
        const angle = j * tau / sides, a = Math.cos(angle), b = Math.sin(angle);
        const sectionWidth = form === 'orbit' ? .23 : .225, sectionHeight = form === 'orbit' ? .105 : .166;
        const n = unit(side.map((v, k) => v * a / sectionWidth + up[k] * b / sectionHeight));
        vertices.push(c.map((v, k) => v + side[k] * a * sectionWidth + up[k] * b * sectionHeight));
        normals.push(n);
        const l = i * sides + j, r = i * sides + (j + 1) % sides;
        const ll = ((i + 1) % sections) * sides + j, rr = ((i + 1) % sections) * sides + (j + 1) % sides;
        triangles.push(l, r, ll, r, rr, ll);
      }
    }
    const result = { vertices, normals, triangles };
    meshes.set(form, result);
    return result;
  }

  // A photographic studio environment in normal space. The soft upper panel, narrow
  // stripbox and coloured floor give a curved surface distinct bright and dark edges.
  const mapSize = 192;
  function lightMap(tint) {
    let hex = tint.replace('#', '');
    if (hex.length === 3) hex = hex.split('').map(ch => ch + ch).join('');
    const color = [0, 2, 4].map(i => parseInt(hex.slice(i, i + 2), 16));
    const map = new Uint32Array(mapSize * mapSize);
    for (let y = 0; y < mapSize; y++) for (let x = 0; x < mapSize; x++) {
      const nx = 2 * x / (mapSize - 1) - 1, ny = 2 * y / (mapSize - 1) - 1;
      const nz = Math.sqrt(Math.max(0, 1 - nx * nx - ny * ny));
      const rx = 2 * nx * nz, ry = 2 * ny * nz, rz = 2 * nz * nz - 1;
      const sky = .5 + .5 * Math.tanh((ry + .08 * rx - .05) * 3.5);
      const panel = Math.exp(-Math.pow((ry - .52 - .24 * rx) / .27, 4)) * (.65 + .35 * Math.max(0, rz));
      const strip = Math.exp(-Math.pow((rx + .64 + .24 * ry) / .10, 2)) * (.45 + .55 * Math.max(0, ry));
      const rim = Math.pow(1 - nz, 3);
      const shade = .055 + .36 * sky + .30 * panel + .11 * rim;
      const pigment = .65 * Math.exp(-Math.pow((ry + .46 - .18 * rx) / .33, 2));
      const rgb = color.map((v, k) => Math.min(255, Math.round([189, 200, 210][k] * shade
        + [119, 121, 117][k] * panel + [135, 139, 143][k] * strip + pigment * v * .88 + 10 * rim)));
      map[y * mapSize + x] = (255 << 24) | (rgb[2] << 16) | (rgb[1] << 8) | rgb[0];
    }
    return map;
  }

  function mount(host) {
    const canvas = document.createElement('canvas');
    canvas.style.cssText = 'display:block;width:100%;height:100%';
    host.append(canvas);
    const ctx = canvas.getContext('2d');
    let pixels, buffer, depth, palette, previousTint, previousFrame;
    return values => {
      const w = Math.max(1, Math.round(values.width ?? 640)), h = Math.max(1, Math.round(values.height ?? 640));
      const scale = Math.min(1.15, 1250 / Math.max(w, h));
      const width = Math.max(1, Math.round(w * scale)), height = Math.max(1, Math.round(h * scale));
      const yaw = (values.yaw ?? 0) * Math.PI / 180, pitch = (values.pitch ?? 0) * Math.PI / 180;
      const tint = values.tint ?? '#5365ee', form = values.form;
      const key = [width, height, yaw, pitch, tint, form].join('/');
      if (key === previousFrame) return;
      previousFrame = key;
      if (tint !== previousTint) { palette = lightMap(tint); previousTint = tint; }
      if (!pixels || canvas.width !== width || canvas.height !== height) {
        canvas.width = width; canvas.height = height;
        pixels = ctx.createImageData(width, height);
        buffer = new Uint32Array(pixels.data.buffer);
        depth = new Float32Array(width * height);
      }
      buffer.fill(0); depth.fill(-Infinity);
      const cy = Math.cos(yaw), sy = Math.sin(yaw), cp = Math.cos(pitch), sp = Math.sin(pitch);
      const rotate = ([x, y, z]) => [cy * x + sy * z, cp * y - sp * (-sy * x + cy * z), sp * y + cp * (-sy * x + cy * z)];
      const model = mesh(form), radius = Math.min(width, height) * .325;
      const projected = model.vertices.map((p, i) => {
        const [x, y, z] = rotate(p), [nx, ny] = rotate(model.normals[i]);
        const lens = 4.8 / (4.8 - z);
        return [width * .5 + x * radius * lens, height * .5 - y * radius * lens, z, nx, ny];
      });
      // Interpolate the surface normal and camera-space depth at each covered pixel.
      // The depth test resolves the knot crossing itself without relying on draw order.
      for (let j = 0; j < model.triangles.length; j += 3) {
        const a = projected[model.triangles[j]], b = projected[model.triangles[j + 1]], c = projected[model.triangles[j + 2]];
        const dx1 = b[0] - a[0], dy1 = b[1] - a[1], dx2 = c[0] - a[0], dy2 = c[1] - a[1];
        const determinant = dx1 * dy2 - dx2 * dy1;
        if (Math.abs(determinant) < .001) continue;
        const minX = Math.max(0, Math.floor(Math.min(a[0], b[0], c[0])));
        const maxX = Math.min(width - 1, Math.ceil(Math.max(a[0], b[0], c[0])));
        const minY = Math.max(0, Math.floor(Math.min(a[1], b[1], c[1])));
        const maxY = Math.min(height - 1, Math.ceil(Math.max(a[1], b[1], c[1])));
        const du = dy2 / determinant, dv = -dy1 / determinant;
        for (let y = minY; y <= maxY; y++) {
          const ry = y + .5 - a[1], rx = minX + .5 - a[0];
          let u = (rx * dy2 - ry * dx2) / determinant, t = (dx1 * ry - dy1 * rx) / determinant;
          for (let x = minX, index = y * width + x; x <= maxX; x++, index++, u += du, t += dv) {
            if (u < 0 || t < 0 || u + t > 1) continue;
            const z = a[2] + u * (b[2] - a[2]) + t * (c[2] - a[2]);
            if (z <= depth[index]) continue;
            depth[index] = z;
            const mx = Math.round((1 + a[3] + u * (b[3] - a[3]) + t * (c[3] - a[3])) * .5 * (mapSize - 1));
            const my = Math.round((1 + a[4] + u * (b[4] - a[4]) + t * (c[4] - a[4])) * .5 * (mapSize - 1));
            buffer[index] = palette[my * mapSize + mx];
          }
        }
      }
      ctx.putImageData(pixels, 0, 0);
    };
  }
  window.ZCMotionSculpture = { mount };
})();
