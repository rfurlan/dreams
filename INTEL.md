# Technical Brief: The *Dreams* (BubbleBath) Renderer

Media Molecule’s *Dreams* runs on the custom **BubbleBath** engine, architected primarily by co-founder and technical director Alex Evans alongside David Smith. Unlike virtually every modern 3D game engine, BubbleBath abandons polygon meshes, UV maps, and traditional triangle asset pipelines. Instead, it represents geometry mathematically as operations on volumetric fields and renders scenes through a hybrid voxel-brick and compute-driven point/splat ("Fleck") pipeline.

Most public technical knowledge of the renderer comes from Evans’ landmark SIGGRAPH 2015 talk (*"Learning from Failure"*), his 2021 High-Performance Graphics keynote (*"Optimising for Artist Happiness"*), Media Molecule’s *Under the Hood* developer streams, and reverse-engineering by PS4 emulator developers.

---

## 1. Scene Representation: CSG Lists & Signed Distance Fields (SDFs)

To ensure user-generated levels require tiny download sizes (often kilobytes rather than gigabytes) while remaining infinitely editable, *Dreams* never stores baked 3D geometry or raw volumetric grids on disk.

* **Edit Lists, Not Trees:** Every sculpture is stored as a linear, chronological list of Constructive Solid Geometry (CSG) operations called "edits" (typically ranging from dozens to over 100,000 edits per sculpture).
* **Analytic SDF Primitives:** Each edit consists of an analytic Signed Distance Field primitive—including spheres, cuboids, cylinders, cones, triangular prisms, toruses, cubic strokes, and "markoids" (super-ellipsoids with variable exponents on `x`, `y`, `z`).
* **Boolean & Soft Blending:** Edits apply additive, subtractive, or color/material-only operations using smooth minimum (`smin`) and smooth maximum (`smax`) functions. Because soft blends expand the spatial radius of influence around an edit, they break naive bounding-box culling—one of the primary engineering hurdles the engine had to solve.

---

## 2. Geometry Evaluation: Hierarchical Culling & Sparse Voxel Bricks

Evaluating 50,000+ SDF edits at every point in space every frame is computationally impossible via brute force. BubbleBath evaluates the CSG edit list asynchronously on the GPU into an intermediate volumetric structure when a sculpture is loaded or modified:

1. **Spatial Subdivision & Edit Culling:** Compute shaders recursively subdivide the sculpture’s bounding volume into coarse frustums/octree cells and prune the edit list for each cell. Any SDF edit whose distance-plus-blend-radius cannot affect the zero-crossing (isosurface) within that region is discarded, achieving >99.9% culling efficiency compared to brute-force evaluation.
2. **Surface Bricks:** At the leaf level, space near the zero-crossing is quantized into small voxel blocks ("bricks", e.g., `8x8x8` or `4x4x4` cells) stored within a Sparse Voxel Octree. On a base 2013 PS4 GPU, the evaluator processes roughly 10 million to 100 million surface voxels per second.
3. **Memory Management ("Thermometer"):** Once evaluated, static sculptures live in a pooled GPU brick/impostor cache. Cloned objects share the exact same evaluated SDF data at near-zero memory cost unless uniquely edited, directly dictating the in-game "Graphics Thermometer" budget.

---

## 3. The Iterative Path & Abandoned Renderers

Before arriving at the shipped renderer, Media Molecule built and scrapped at least four distinct rendering architectures between 2011 and 2015:

| Prototype Architecture | How It Worked | Why It Was Abandoned |
| :--- | :--- | :--- |
| **GPU Raymarching / Brick Raycasting** | Raycast directly through SDFs or Sparse Voxel Octree bricks per pixel. | Divergent rays and transparent/painterly edges tanked PS4 frame times; hard to achieve rough, loose brushwork. |
| **Marching Cubes & Dual Contouring** | Converted SDF bricks into dense triangle meshes via compute shaders. | Produced millions of tiny sub-pixel "sliver" triangles that choked hardware rasterizers, exhibited mushy edges, and locked the art style into shiny plastic/clay. |
| **GigaVoxels / Brick Impostors ("Brick Engine")** | Rendered hierarchical voxel bricks in object-order via hardware rasterization. | Fast and cohesive for solid surfaces, but struggled to unify solid sculptures with loose 3D paint strokes and fluffy organic edges. |
| **Pure Atomic Point Clouds (2015 Prototype)** | Bypassed hardware triangle rasterization completely; projected billions of single-pixel points via compute shaders using 64-bit `atomicMin` (packing depth in the top 32 bits and payload/color in the bottom 32 bits). | Brilliant for painterly fuzz and infinite LOD, but pure 1-pixel atomic splats suffered from close-up holes, severe atomic contention, and difficulty forming crisp, opaque hard surfaces. |

---

## 4. The Shipped "Fleck" Renderer: Hybrid Splatting & Temporal Accumulation

A common misconception (stemming from readers referencing only the 2015 SIGGRAPH slides) is that the final 2020 retail build of *Dreams* renders purely via single-pixel `atomicMin` software point clouds. As Evans later clarified in *Under the Hood* streams, the shipped renderer is a **hybrid architecture** uniting the "Brick Engine" with multi-scale textured splats called **Flecks**.

* **Surface Sampling into Flecks:** Rather than meshing voxel bricks into watertight triangles, the engine generates dense surface samples across the SDF brick isosurfaces (ordered along a 3D Hilbert curve for spatial cache locality and fast continuous Level-of-Detail scaling).
* **Textured Brush Quads & Compute Splatting:** Each surface point acts as an anchor for a "Fleck"—an oriented billboard/quad textured with procedural or artist-authored alpha brush strokes (impasto dabs, hatching, grass blades, stipples). Unbound 3D paintings bypass SDF bricks entirely and emit flecks directly along spline strokes.
* **Unified Multi-Resolution Pipeline:**
  * **Close to the camera:** Individual flecks expand into screen-aligned or surface-tangent textured quads rasterized with stochastic alpha (alpha-to-coverage / dithering rather than expensive sorting), giving every surface its signature tactile, brush-painted edge.
  * **In the distance:** Geometry gracefully degrades by dropping points along the Hilbert-ordered point cloud and falling back to compact brick/point splatting, avoiding traditional polygon LOD "pop-in".
* **Heavy Temporal Integration:** Because flecks use stochastic alpha, sub-pixel jitter, and coarse point densities per frame to stay within a 30/60 FPS budget, a raw single frame of *Dreams* looks extraordinarily noisy and dithered. An aggressive custom Temporal Anti-Aliasing (TAA) and temporal accumulation pass reprojects motion vectors across multiple frames to resolve jittered flecks into solid, smooth, anti-aliased surfaces and soft out-of-focus depth-of-field bokeh.

---

## 5. Shadowmap-Free Volumetric Lighting & Global Illumination

Because scenes are populated by millions of jittered, fuzzy flecks and dynamic user-placed lights, traditional shadow maps and baked lightmaps would be prohibitively slow and full of aliasing artifacts.

* **Cascaded Froxel / Voxel Radiance Volumes:** *Dreams* maintains a dynamic volumetric representation of scene opacity and albedo around the camera (using cascaded voxel grids and view-frustum-aligned froxels).
* **Wavefront Light Propagation & Cone Tracing:** Direct shadows, ambient occlusion, and multi-bounce global illumination are computed directly inside these 3D volumes via compute shaders—radiating light outward in volumetric "shells" and performing voxel cone tracing against the scene's coarse SDF/brick occupancy.
* **Free Subsurface Scattering & Soft Shadows:** Because lighting is evaluated volumetrically rather than via crisp depth-buffer shadow maps, all shadows naturally exhibit physically plausible penumbras (softening with distance), and translucent/waxy materials achieve subsurface scattering simply by adjusting cone-trace step offsets into the light volume.

---

## 6. Why Emulators Struggle With BubbleBath

From a GPU hardware standpoint, *Dreams* utilizes the PlayStation 4's AMD GCN architecture far closer to an offline GPGPU compute workstation than a standard DirectX/Vulkan game:

* **Asynchronous Compute & Custom Command Buffers:** BubbleBath constructs GPU draw and dispatch calls directly on the GPU itself via Asynchronous Compute engines and low-level PS4 `GNM` memory ring-buffers, bypassing standard CPU-driven draw queues.
* **GCN Wave64 & Atomic Contention:** Its culling, brick evaluation, and splatting shaders rely heavily on GCN-specific 64-wide wavefront lane intrinsics, shared LDS (Local Data Share) memory barriers, and 64-bit integer atomics that do not map cleanly to standard desktop Vulkan pipelines without specialized shader recompilation patches.
