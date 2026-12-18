nydus-lxp landed and deployed (Isaac evidence, for Ziph's card closure).

Landing: fresh `git ls-remote origin main` at push = becdba2f94a7087aee0c144f265b7653921a7d32 (settle); plain ff-push becdba2..8b821d3; proven by fresh ls-remote after push: 8b821d37d8704c5899ffd09b07d7e7c0694ac4ea refs/heads/main. Commits: 4ebe887 acceptance (red), 8b821d3 implementation (engine proves registry + scenario_claims/registered_claims views, codegen #[proves] macro, cli lint --spec/--claims-binary, NPAP proves coverage, README spec incl. Removed entry).

Gates on the landed tree: cargo test --locked --workspace 219 passed, 0 failed, 27 binaries ok (monitor-watched rerun; log totals verified on disk); clippy workspace 0 warnings; fmt clean; acceptance (engine/tests/proves_acceptance.rs) 3/3.

Release build: cargo build --release --locked -p namako_cli exit 0 from the landed head. Binary sha256 f69e619e0842f6b6543f42933ab686bf356132d9cb60b045b0d66fdfc729f2e0, installed at ~/.local/bin/namako on each host with sha256 readback identical to the build:
- White-Dino: f69e619e0842f6b6543f42933ab686bf356132d9cb60b045b0d66fdfc729f2e0 (installed by Isaac from target/release/namako)
- Worktop (ccarpenter@worktop): f69e619e0842f6b6543f42933ab686bf356132d9cb60b045b0d66fdfc729f2e0 (scp + ssh sha256sum readback)
- Newtop (ccarpenter@svw-39e8yh): f69e619e0842f6b6543f42933ab686bf356132d9cb60b045b0d66fdfc729f2e0 (scp + ssh sha256sum readback)
- Lifetop (connor@lifetop): f69e619e0842f6b6543f42933ab686bf356132d9cb60b045b0d66fdfc729f2e0 (already present; sha256sum read back by Isaac 2026-12-18, reported to Ziph seq 404177)

No clerc pin exists yet; the pin lands with p45 (claims views), so clerc was unchanged by this landing. Card nydus-lxp comment carries the landing line (history-00000000000000349190); Maintainer Nash notified seq 404144.
