# XFeat weights

The build fetches `xfeat.pt` (see `../build.rs`); the repository keeps no model weights
in git. It is the unmodified `weights/xfeat.pt` from
[verlab/accelerated_features](https://github.com/verlab/accelerated_features) at commit
`e92685f57f8318b18725c5c8c0bd28c7fe188d9a`, by Guilherme Potje, Felipe Cadar, Andre
Araujo, Renato Martins and Erickson R. Nascimento ("XFeat: Accelerated Features for
Lightweight Image Matching", CVPR 2024). It is licensed under the Apache License 2.0;
the full text is in `LICENSE-xfeat-Apache-2.0`, copied from that repository.

SHA-256 `0f5187fd7bedd26c7fe6acc9685444493a165a35ecc087b33c2db3627f3ea10b`, checked by
the build script before the file is compiled in, and again by a unit test against
`xfeat::WEIGHTS_SHA256`. For an offline build, set `XFEAT_WEIGHTS` to a local copy. Approved for use in
`compliance/model-registry.toml`.

It is compiled into the desktop app, so the app itself works offline.
