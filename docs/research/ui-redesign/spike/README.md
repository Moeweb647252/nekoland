# egui spike（ui-redesign.md §7）

在 smithay 的 `GlesRenderer`（surfaceless EGL）上用 egui 0.37 + egui_glow 画顶栏、Wi-Fi 菜单、控制中心和一页 Launchpad，再由 smithay 合成。测量重画耗时、空闲时的重画请求、GL 状态干扰、三种输入方式的结果、内存。

```sh
# 字体：Inter-Regular.otf、Inter-SemiBold.otf（Debian fonts-inter）
#       NotoSansCJK-Regular.ttc、NotoSansCJK-Bold.ttc（Debian fonts-noto-cjk）
cargo build --release
./target/release/ui-spike --out out --fonts <字体目录> --icons icons
./target/release/ui-spike --fonts <字体目录> --icons icons --cpu-only x   # 只测 egui 自己的内存

# 平板
cargo build --release --target aarch64-unknown-linux-gnu --bins
```

- `src/bin/baseline.rs` 是体积对照：同样链接 smithay、resvg、png、memmap2，但没有 egui。
- `icons/` 里是 Material Symbols Rounded 的 SVG（Apache-2.0）。
- 结果见 `../spike-*-report.txt` 和 `../spike-tablet-*.png`。
