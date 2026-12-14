# What the product must do to use its models

Collected from the conditions in `model-registry.toml`. These apply when the relevant
tier ships. The registry checker prints them as notices whenever code references one of
these models.

## Terms of service (when cloud tiers launch)

- **BigCode OpenRAIL-M use restrictions** (StarVector, through its StarCoder base
  models). Put Attachment A's use restrictions, or a set with the same effect, into the
  terms that govern users of Tier 3b semantic SVG (paragraphs 4 and 5.1). The BigCode
  FAQ allows adapting the wording for a SaaS contract.
- **DINOv3 prohibited uses** (TRELLIS.2 3D tier; BiRefNet-V2 if adopted). No ITAR-regulated
  activity and no military, warfare, nuclear, espionage or weapons end uses. Users who
  are targets of trade controls are not allowed.

## Notices shipped with the product

- If DINOv3, or a model containing it, is ever distributed or made available to a
  third party, include a copy of the DINOv3 License (section 1.b.i). Running it inside
  our own cloud workers and returning only outputs is the low-exposure case; shipping
  weights to devices is the high-exposure case.
- State that StarVector is derived from a BigCode OpenRAIL-M model.
- MIT/Apache notices for TRELLIS.2, BiRefNet, RF-DETR, VTracer, SigLIP and PyTorch3D go
  in `THIRD_PARTY_NOTICES.md` when their code or weights are vendored.

## Engineering conditions

- **TRELLIS.2:** replace nvdiffrast in the GLB texture bake and drop nvdiffrec before
  the 3D tier ships ([issue #2](https://github.com/MartinMontero/UniversalSpatialBridge/issues/2)).
  CI enforces the deny list.
- **BiRefNet:** load checkpoints from `ZhengPeng7/` only. Third-party re-uploads need
  their own registry entry. Prefer V1; V2 brings in DINOv3.
- **DINOv3:** it's gated on Hugging Face, so the deployment's HF account has to accept
  the license before workers can download it.

## Residual risks on record (not blockers)

- BiRefNet's training data (DIS5K) and its ImageNet-pretrained backbones carry their
  own commercial-use caveats, which the author has flagged. This is common to most
  vision models trained on public datasets.
