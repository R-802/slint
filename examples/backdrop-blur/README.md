# `backdrop-blur` — implementation report

Branch `feat/backdrop-blur-master`. Originally developed on `v1.17.1`
(`cf62c975c311e7036d599ed8ed0b7e6a8386a934`) and rebased onto `master`; the pre-rebase branch is
kept at the tag `backup/backdrop-blur-v1171`.

`Rectangle` gains a `backdrop-blur` length property that blurs the content already composited
behind it, clipped to the rectangle's rounded geometry:

```slint
Rectangle {
    backdrop-blur: 24px;        // blurs what is behind this rectangle
    background: #ffffff20;      // translucent tint over the blurred backdrop
    border-radius: 16px;        // the blur is clipped to this
}
```

The compiler lowers the property into a sibling `BackdropBlur` element inserted *before* the
rectangle — the same way `drop-shadow-*` lowers to `BoxShadow`. The Skia renderer implements that
element as a single `save_layer` with `SaveLayerRec::backdrop`.

## Running the demos

```sh
# Skia / Ganesh OpenGL
SLINT_BACKEND=winit-skia-opengl \
  cargo run -p slint-viewer --no-default-features \
  --features backend-winit,renderer-skia-opengl -- examples/backdrop-blur/demo.slint

# nesting regressions (Opacity / cached layer)
… -- examples/backdrop-blur/nesting.slint
```

`spike.slint` is the fixture that drove the throwaway `SLINT_SPIKE_BLUR` spike (a hard-coded blur in
`draw_border_rectangle`) used to prove the Skia mechanism before any of this was built. It carries no
`backdrop-blur` property, so it compiles against unpatched Slint too; the spike code itself is gone.

`demo.slint` covers the acceptance cases: animated gradient + hard-edged stripes behind the panels,
a moving disc under a static panel, two overlapping panels, square corners, a `0px` control, a
partly offscreen panel, and a live blur-radius slider.

Frame metrics need `RUST_LOG=debug` as well as `SLINT_DEBUG_PERFORMANCE`, because
`i_slint_core::debug_log!` routes through the `log` crate in this build; without a logger the
output is dropped:

```sh
RUST_LOG=debug SLINT_DEBUG_PERFORMANCE=refresh_full_speed,console SLINT_BACKEND=winit-skia-opengl …
```

## Files changed

| File | Change |
| --- | --- |
| `internal/compiler/typeregister.rs` | `RESERVED_BACKDROP_PROPERTIES`, chained into `reserved_properties()` |
| `internal/compiler/builtins.slint` | `BackdropBlur` builtin element (internal, expands to parent geometry) |
| `internal/compiler/passes/lower_backdrop_blur.rs` | **new** — lowering pass |
| `internal/compiler/passes.rs` | registers the pass, after `lower_shadows` |
| `internal/compiler/layout.rs` | `BackdropBlur` added to the implicit-layout builtin list |
| `internal/compiler/tests/lower_backdrop_blur.rs` | **new** — 5 lowering tests |
| `internal/core/items.rs` | `BackdropBlur` item + vtable |
| `internal/core/item_rendering.rs` | `draw_backdrop_blur` (defaulted), `SUPPORTS_BACKDROP_BLUR`, cull-list entry |
| `internal/core/partial_renderer.rs` | forwards `draw_backdrop_blur` |
| `internal/renderers/skia/itemrenderer.rs` | the `save_layer` implementation; capability = `true` |
| `internal/renderers/software/lib.rs` | capability = `false` |
| `internal/interpreter/item_registry.rs` | registers the item factory (`ItemRegistry::build`) |
| `api/cpp/cbindgen.rs` | exports the item struct to the C++ headers |

## Corrections to the plan

1. **The clip must precede `save_layer`, not follow it.** The plan (§2 spike, §3.5) issues
   `clip_rrect` *after* `save_layer`. Skia composites a layer on restore using the clip that was in
   effect **when the layer was saved**, so a clip set afterwards never restricts the restore: the
   blurred backdrop was composited over the entire layer bounds. Visible symptom: every panel had a
   soft rectangular halo `3σ` wide around it, and content drawn earlier (Panel A's text) was sliced
   at the neighbouring panel's layer-bounds edge. Fixed by clipping first.
2. **Two registration sites the plan does not list**, both required:
   `internal/interpreter/dynamic_item_tree.rs` (`rtti_for::<BackdropBlur>()`) — without it the
   interpreter, and therefore `slint-viewer` and the live preview, cannot instantiate the item — and
   `internal/core/partial_renderer.rs` (`forward_rendering_call!`), so the call survives the
   partial-rendering wrapper.
3. **`i-slint-renderer-skia` has no `gl` feature** at v1.17.1; the OpenGL feature is `opengl`
   (others: `wayland`, `x11`, `vulkan`, `kms`, `wgpu-*`, default `softbuffer`).
4. **On Windows the default Skia surface is softbuffer (CPU), not GPU.** `skia_backend_opengl` is
   `any(feature = "opengl", not(any(apple, windows, wasm32)))`, so a plain `SLINT_BACKEND=skia` run
   here is *not* the GPU path. Ganesh GL requires building with `renderer-skia-opengl` and running
   `SLINT_BACKEND=winit-skia-opengl`. Confirmed at runtime by
   `Slint: Build config: debug; Backend: Skia renderer (skia backend opengl; surface: 32 bpp)`.
5. **The plan's `demo.slint` cannot run before §3 lands** (it uses the not-yet-existing property), so
   the spike was driven by a separate `spike.slint` with no `backdrop-blur` in it.
6. `BoxShadow`'s radius helper is named `logical_border_radius`, not `border_radius`; the new item
   follows the existing name.

## Rebase onto master

The feature was written against the `v1.17.1` release branch and later replayed onto `master`. Four
API drifts had to be absorbed, all mechanical:

| Drift on master | Adaptation |
| --- | --- |
| `combine_clip` lost its `border_width` parameter (Skia renderer) | kept master's signature; the new method sits above it |
| `internal/interpreter/dynamic_item_tree.rs` was split up; `rtti_for` is gone | the item is registered in `ItemRegistry::build` in `internal/interpreter/item_registry.rs` |
| `layout.rs` replaced the inline builtin name list with `has_no_intrinsic_size` | `"BackdropBlur"` added to that helper's list |
| `Element::bindings` is now the sealed `Bindings` newtype; items take `&mut MouseCursorInner` | `set_binding` / `take_binding` / `binding` accessors, and the new parameter type |

Everything else applied unchanged, and the acceptance results below were re-verified after the
rebase: the demo renders identically and the five lowering tests still pass.

## Acceptance matrix

| # | Case | Result | Evidence |
| --- | --- | --- | --- |
| 1 | Panel over animated gradient | **pass** | stripes sharp outside panels, smeared inside; blur content differs between frames |
| 2 | Moving disc under a static panel | **pass** | disc is hard-edged outside Panel A and diffuse inside it, tracking its motion |
| 3 | Panel A / Panel B overlap | **pass** | B blurs A's composited result including A's tint |
| 4 | Rounded corners | **pass** | antialiased, no bleed outside the rrect (after the clip-order fix) |
| 5 | Square-cornered panel | **pass** | clean right angles, no corner artefacts |
| 6 | `backdrop-blur: 0px` | **pass** | stripes stay sharp inside the control panel; `sigma < 0.25` returns before any layer is allocated |
| 7 | Panel edges | **pass** | no halo with `TileMode::Clamp`; switching the spike to `Decal` produced the predicted dark rim, so the tile mode is doing the work |
| 8 | Slider 0 → 80px live | **pass** | synthetic drag 6px → 80px, smooth, no crash; working set flat at 151.2 MB during and 4 s after |
| 9 | Panel partly offscreen | **pass** | the `x: -60px` panel renders blurred — cull-list entry works |
| 10 | 2× scale factor | **pass** | `SLINT_SCALE_FACTOR=2`, 1816×1279 physical, blur reach scales with DPI |
| 11 | `backdrop-blur` on a non-Rectangle | **pass** | `error: The backdrop-blur property is only supported on Rectangle elements right now`, with source span, exit 255, no panic |
| 12 | Software renderer | **pass** | `SoftwareRenderer` builds and runs; panels render as flat unblurred tint, no crash. Skia's *software surface* (`winit-skia-software`), which does use partial rendering, renders the blur correctly |
| 13 | Existing test suite | **pass (scoped)** | see below |
| 14 | Blur inside `Opacity` / cached `Layer` | **documented** | both render with no blur at all — plain tint, stripes stay sharp. No crash, no garbage, no black panel; it degrades rather than corrupting |
| 15 | Frame cost | **measured** | see below |

### 13 — test suites

| Suite | Result |
| --- | --- |
| `cargo test -p i-slint-compiler` | 296 unit + 1 `consistent_styles` + 1 `llr_lowering` + 2 `lower_shadows` + 2 `syntax_tests` + **5 new `lower_backdrop_blur`** — all pass, 0 failures |
| `cargo test -p i-slint-core` | 265 pass, 0 fail |
| `cargo test -p slint-interpreter --features internal` | 15 pass + 10 doc-tests pass |

Two failures are **pre-existing at `v1.17.1`** and independent of this branch, both in files this
branch does not touch:

- `cargo test -p slint-interpreter` *without* `--features internal` cannot compile:
  `internal/interpreter/tests.rs:46` calls `create_with_existing_window`, which is
  `#[cfg(feature = "internal")]` at `internal/interpreter/api.rs:1141`.
- `i-slint-core` doc-tests fail with ``could not find `live_preview` in `sp` `` at
  `internal/core/api.rs:931/1184/1246` — feature-gated symbols used in doc examples.

`cargo test --workspace` was **not run**: it pulls in the C++, Node and driver suites, which need
toolchains beyond the scope of this change. The scoped runs above cover every crate this branch
modifies except the Skia and software renderer crates, which have no test targets of their own and
are covered by the visual matrix instead.

### 15 — frame cost

Debug build, Skia/Ganesh GL, this machine's compositor caps windowed output at ~160 fps
(≈6.25 ms/frame); the swap interval was uncapped for the run and made no difference, so anything at
the cap is *below* the measurable floor rather than exactly that cost.

| Config (900×620) | ms/frame |
| --- | --- |
| 0 panels | 6.28 |
| 1 panel, r=24 | 6.26 |
| 1 panel, r=60 | 6.23 |
| 4 panels, r=24 | 6.30 |
| 4 panels, r=60 | 6.26 |

All at the cap — 4 blurred panels cost nothing measurable. Scaling up (1200×800) until the cost
clears the floor:

| Config (1200×800) | ms/frame | vs. no-blur baseline |
| --- | --- | --- |
| 36 panels, no blur | 6.25 | — |
| 16 panels, r=24 / r=60 | 6.25 | at the cap |
| 36 panels, r=24 | 6.86 | +0.61 ms (≈0.017 ms/panel) |
| 36 panels, r=60 | 7.78 | +1.53 ms (≈0.042 ms/panel) |

Radius has a real but sub-linear effect; panel *count* dominates, consistent with one `save_layer`
round trip per panel.

## Known limitations

- Inside an `Opacity` element or a `cache-rendering-hint` layer the blur is skipped (case 14). Both
  draw into a transparent-cleared offscreen surface, so there is no prior content for the backdrop
  filter to read. Out of scope here; documented deliberately.
- Only `Rectangle` carries the property, by design.
- Blur sigma is clamped to 40 physical px, and radii under 0.5 px skip the layer entirely.
- Dirty-region correctness was not exercised beyond the observation in case 12; GPU Skia does not
  use partial rendering, and the software path ignores the blur.
