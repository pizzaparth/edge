/** One die: a rounded cube of glossy resin, with the pips drawn in the shader. */
import { MeshPhysicalMaterial } from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';

export const dieGeometry = (detail: number) => new RoundedBoxGeometry(1, 1, 1, detail, 0.17);

/** Opposite faces add up to seven, as on a real die. */
const PIPS = `
varying vec3 vPlace;
varying vec3 vAxisX;
varying vec3 vAxisY;
varying vec3 vAxisZ;

// Distance to the nearest pip, and the direction to its middle.
vec3 nearestPip(vec2 p, int n) {
  vec3 best = vec3(9.0, 0.0, 0.0);
  vec2 spots[7];
  spots[0] = vec2(0.0);
  spots[1] = vec2(0.23, 0.23);
  spots[2] = vec2(-0.23, -0.23);
  spots[3] = vec2(-0.23, 0.23);
  spots[4] = vec2(0.23, -0.23);
  spots[5] = vec2(0.23, 0.0);
  spots[6] = vec2(-0.23, 0.0);
  for (int i = 0; i < 7; i++) {
    bool on = i == 0 ? (n % 2 == 1) : i < 3 ? n > 1 : i < 5 ? n > 3 : n == 6;
    if (!on) continue;
    vec2 away = p - spots[i];
    float d = length(away);
    if (d < best.x) best = vec3(d, away);
  }
  return best;
}
`;

export function dieMaterial(): MeshPhysicalMaterial {
  const material = new MeshPhysicalMaterial({
    roughness: 0.24,
    clearcoat: 1,
    clearcoatRoughness: 0.05,
    envMapIntensity: 1,
  });
  material.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace(
        '#include <common>',
        `#include <common>
        varying vec3 vPlace;
        varying vec3 vAxisX;
        varying vec3 vAxisY;
        varying vec3 vAxisZ;`,
      )
      .replace(
        '#include <begin_vertex>',
        `#include <begin_vertex>
        vPlace = position;
        #ifdef USE_INSTANCING
          mat3 turn = mat3(modelViewMatrix) * mat3(instanceMatrix);
        #else
          mat3 turn = mat3(modelViewMatrix);
        #endif
        vAxisX = normalize(turn[0]);
        vAxisY = normalize(turn[1]);
        vAxisZ = normalize(turn[2]);`,
      );
    shader.fragmentShader = shader.fragmentShader
      .replace('#include <common>', `#include <common>\n${PIPS}`)
      .replace(
        '#include <color_fragment>',
        `#include <color_fragment>
        vec3 size = abs(vPlace);
        vec2 on;
        int number;
        vec3 across;
        vec3 up;
        if (size.x > size.y && size.x > size.z) {
          on = vPlace.yz; number = vPlace.x > 0.0 ? 1 : 6; across = vAxisY; up = vAxisZ;
        } else if (size.y > size.z) {
          on = vPlace.xz; number = vPlace.y > 0.0 ? 2 : 5; across = vAxisX; up = vAxisZ;
        } else {
          on = vPlace.xy; number = vPlace.z > 0.0 ? 3 : 4; across = vAxisX; up = vAxisY;
        }
        vec3 pip = nearestPip(on, number);
        float soft = max(fwidth(pip.x), 0.004);
        float inside = 1.0 - smoothstep(0.086 - soft, 0.086 + soft, pip.x);
        // Pale dice get dark pips.
        float light = dot(diffuseColor.rgb, vec3(0.3, 0.6, 0.1));
        vec3 paint = mix(vec3(1.0), vec3(0.80, 0.10, 0.22), step(0.74, light));
        diffuseColor.rgb = mix(diffuseColor.rgb, paint, inside);
        `,
      )
      .replace(
        '#include <emissivemap_fragment>',
        `#include <emissivemap_fragment>
        // Light travels through the resin: edges glow, and the side away from the sun stays warm.
        float facingEye = clamp(dot(normalize(vNormal), normalize(vViewPosition)), 0.0, 1.0);
        float edge = pow(1.0 - facingEye, 1.6);
        vec3 body = vColor.rgb;
        totalEmissiveRadiance += body * body * (0.10 + 0.55 * edge) * (1.0 - inside);
        totalEmissiveRadiance += paint * inside * 0.16;`,
      )
      .replace(
        '#include <normal_fragment_maps>',
        `#include <normal_fragment_maps>
        // Each pip is a shallow bowl.
        vec2 lean = pip.yz / 0.086 * inside * 0.7;
        normal = normalize(normal - across * lean.x - up * lean.y);`,
      );
  };
  return material;
}
