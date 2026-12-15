import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))

import check_models  # noqa: E402

REGISTRY = check_models.load_registry(check_models.DEFAULT_REGISTRY)


def run(files, strict=False):
    return check_models.check(files, REGISTRY, strict=strict)


class DeniedModels(unittest.TestCase):
    def test_rmbg_weights_are_blocked(self):
        r = run({"cloud-gpu/matting.py": 'AutoModel.from_pretrained("briaai/RMBG-2.0")'})
        self.assertTrue(any("BRIA RMBG" in e for e in r.errors), r.errors)

    def test_ultralytics_dependency_is_blocked(self):
        r = run({"cloud-gpu/requirements.txt": "ultralytics==8.3.0\n"})
        self.assertTrue(any("Ultralytics" in e for e in r.errors), r.errors)

    def test_rfdetr_plus_is_blocked(self):
        r = run({"cloud-gpu/pyproject.toml": 'deps = ["rfdetr[plus]>=1.2"]'})
        self.assertTrue(any("plus" in e for e in r.errors), r.errors)

    def test_nvdiffrast_is_blocked(self):
        r = run({"cloud-gpu/setup.sh": "pip install git+https://github.com/NVlabs/nvdiffrast"})
        self.assertTrue(any("nvdiffrast" in e for e in r.errors), r.errors)

    def test_hunyuan_submodule_is_blocked(self):
        r = run({".gitmodules": '[submodule "x"]\n\turl = https://github.com/Tencent/Hunyuan3D-2\n'})
        self.assertTrue(any("Hunyuan3D" in e for e in r.errors), r.errors)


class RegistryCoverage(unittest.TestCase):
    def test_unregistered_hf_model_fails(self):
        r = run({"cloud-gpu/x.py": 'hf_hub_download(repo_id="someone/new-model", filename="m.onnx")'})
        self.assertTrue(any("not in compliance/model-registry.toml" in e for e in r.errors), r.errors)

    def test_unregistered_weight_download_fails(self):
        r = run({"desktop-tauri/build.rs": 'const URL: &str = "https://example.com/models/new_net.onnx";'})
        self.assertTrue(any("not in compliance/model-registry.toml" in e for e in r.errors), r.errors)

    def test_registered_weight_downloads_pass_with_notices(self):
        r = run({
            "a/build.rs": '"https://raw.githubusercontent.com/verlab/accelerated_features/e92685f/weights/xfeat.pt"',
            "b/build.gradle.kts": 'url = "https://storage.googleapis.com/mediapipe-models/interactive_segmenter/magic_touch/float32/1/magic_touch.tflite"',
        })
        self.assertEqual(r.errors, [])
        self.assertEqual(len(r.notices), 2, r.notices)

    def test_unregistered_submodule_fails(self):
        r = run({".gitmodules": '[submodule "y"]\n\turl = https://github.com/someone/thing.git\n'})
        self.assertEqual(len(r.errors), 1, r.errors)

    def test_pending_model_warns_but_passes(self):
        reg = [check_models.Entry("X", "pending", [check_models.re.compile("^acme/")])]
        r = check_models.check({"a.py": 'from_pretrained("acme/model")'}, reg)
        self.assertEqual(r.errors, [])
        self.assertEqual(len(r.warnings), 1)

    def test_pending_model_fails_in_strict_mode(self):
        reg = [check_models.Entry("X", "pending", [check_models.re.compile("^acme/")])]
        r = check_models.check({"a.py": 'from_pretrained("acme/model")'}, reg, strict=True)
        self.assertEqual(len(r.errors), 1)

    def test_approved_model_with_conditions_reports_notice(self):
        r = run({"cloud-gpu/x.py": 'from_pretrained("ZhengPeng7/BiRefNet-matting")'})
        self.assertEqual((r.errors, r.warnings), ([], []))
        self.assertTrue(any("BiRefNet" in n for n in r.notices))

    def test_third_party_birefnet_reupload_is_not_covered(self):
        r = run({"cloud-gpu/x.py": 'from_pretrained("twfx4062/BiRefNet")'})
        self.assertTrue(any("not in compliance/model-registry.toml" in e for e in r.errors), r.errors)

    def test_trellis_pipeline_models_are_registered(self):
        src = (
            'Trellis2ImageTo3DPipeline.from_pretrained("microsoft/TRELLIS.2-4B")\n'
            'DINOv3ViTModel.from_pretrained("facebook/dinov3-vitl16-pretrain-lvd1689m")\n'
            'AutoModelForImageSegmentation.from_pretrained("ZhengPeng7/BiRefNet")\n'
        )
        r = run({"cloud-gpu/trellis.py": src})
        self.assertEqual(r.errors, [])
        self.assertEqual(len(r.ok), 3)
        self.assertIn("Meta DINOv3 (e.g. facebook/dinov3-vitl16-pretrain-lvd1689m)", r.notices)

    def test_starvector_stack_is_registered(self):
        src = (
            'from_pretrained("starvector/starvector-8b-im2svg")\n'
            'model_name = "bigcode/starcoder2-7b"\n'
            'model_name = "google/siglip-large-patch16-384"\n'
        )
        r = run({"cloud-gpu/svg.py": src})
        self.assertEqual(r.errors, [])
        self.assertEqual(len(r.ok), 3)

    def test_trellis_texture_bake_with_nvdiffrast_fails(self):
        r = run({"cloud-gpu/o_voxel/postprocess.py": "import nvdiffrast.torch as dr\n"})
        self.assertTrue(any("nvdiffrast" in e for e in r.errors), r.errors)

    def test_kaolin_is_blocked(self):
        r = run({"cloud-gpu/requirements.txt": "kaolin==0.17.0\n"})
        self.assertTrue(any("Kaolin" in e for e in r.errors), r.errors)

    def test_pytorch3d_rasterizer_passes(self):
        r = run({"cloud-gpu/bake.py": "from pytorch3d.renderer.mesh import rasterize_meshes\n"})
        self.assertEqual(r.errors, [])

    def test_approved_submodule_passes(self):
        r = run({".gitmodules": '[submodule "v"]\n\turl = https://github.com/visioncortex/vtracer.git\n'})
        self.assertEqual(r.errors, [])
        self.assertEqual(len(r.ok), 1)

    def test_plain_code_passes(self):
        r = run({"desktop-tauri/src/main.rs": "fn main() { println!(\"hi\"); }"})
        self.assertEqual((r.errors, r.warnings), ([], []))


class Scope(unittest.TestCase):
    def test_docs_and_registry_are_not_scanned(self):
        self.assertFalse(check_models.should_scan("docs/day0-audit.md"))
        self.assertFalse(check_models.should_scan("compliance/model-registry.toml"))
        self.assertFalse(check_models.should_scan("cloud-gpu/README.md"))
        self.assertTrue(check_models.should_scan("cloud-gpu/worker.py"))
        self.assertTrue(check_models.should_scan(".gitmodules"))


if __name__ == "__main__":
    unittest.main()
