# 肥牛串流

在电视上发现、配对局域网内的 Sunshine 主机，并通过 Moonlight 启动串流。应用以独占模式运行。按 Home 退出本地串流，主机游戏继续运行。

## 运行组件

默认包查找 `app/runtime/moonlight` 或 `/usr/bin/moonlight`，不包含 Moonlight 本体。可在打包时设置 `FN_MOONLIGHT_RUNTIME`，指向含可执行文件的本地目录。配对密钥保留在应用私有目录。

使用 [Moonlight Qt](https://github.com/moonlight-stream/moonlight-qt) 时注意 Qt 插件与 SDL 的 Wayland 支持。6.2.0 AppImage 在开发容器中需要匹配的 Qt offscreen 插件和 OpenGL 库，见 `scripts/runtime.sh`。重新分发前核对上游许可和源码交付要求。

已用测试替身验证配对、列表与生命周期。真实 Sunshine 串流、手柄、音频、硬解、HDR 和延迟需要在目标设备测试。

## 构建 x86 调试包

安装 Rust、Zig 0.14.1 和 fnpack。将 [肥牛桌面](https://github.com/dawnings/fn-desktop) 放在同级目录 `../飞牛桌面`，UI 通过相对路径引用其中的 `shell` 库。

```sh
rustup target add x86_64-unknown-linux-musl x86_64-unknown-linux-gnu
bash scripts/build.sh x86_64/generic
bash scripts/package.sh x86_64/generic
```

产物位于 `dist/x86_64/generic/`。安装前先部署匹配的肥牛桌面。默认未签名包仅供调试。

GitHub 仓库为 [dawnings/fn-desktop-moonlight](https://github.com/dawnings/fn-desktop-moonlight)。应用 ID 为 `fn-desktop-stream`。 参见[贡献规范](CONTRIBUTING.md)。
