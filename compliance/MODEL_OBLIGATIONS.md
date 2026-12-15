# What the product must do to use its models

Collected from the conditions in `model-registry.toml`. The registry checker prints
them as notices whenever code references one of these models.

**Basis:** UniversalSpatialBridge is built for the general public (Martin, 2026-12-14).
The obligations below therefore assume the worst case for every model: the model, or a
derivative of it, is distributed or made available to members of the public, whether
the weights ship inside an app or the model runs as a hosted service. The repository
code itself is MIT (`LICENSE`).

## 1. Terms of service shown to every user

The public terms of service (and the end-user license for any downloadable app) must
contain these restrictions, or wording with the same effect.

- **BigCode OpenRAIL-M use restrictions** (StarVector, through `bigcode/starcoderbase-1b`
  and `bigcode/starcoder2-7b`). The BigCode license page says the model and its
  modifications may be shared under any legal agreement on two conditions. The agreement
  must include "the license agreement paragraph related to the responsible use of the
  model (i.e., paragraph 4) or a similar provision that accomplishes the same purpose",
  and "the use restrictions (i.e., Attachment A) or a similar set of restrictions that
  accomplish the same purpose". Its FAQ on paragraph 5.1.b allows the wording to be
  adapted for a SaaS contract, provided the intent is kept: compliance with Attachment A
  is a condition of use. So the terms every user accepts, free or paid, must include
  both.
- **DINOv3 prohibited uses** (TRELLIS.2 3D tier; BiRefNet-V2 if adopted). From DINOv3
  License section 1.b.v: no use "for any activities subject to the International
  Traffic in Arms Regulations (ITAR) or end uses prohibited by Trade Controls, including
  those related to military or warfare purposes, nuclear industries or applications,
  espionage, or the development or use of guns or illegal weapons". Users who are the
  target of sanctions or trade controls may not use it either.
- **DINOv3 reverse engineering** (section 1.b.iv): the product must not involve or
  encourage reverse engineering of the DINO Materials.

## 2. License texts and notices shipped with the product

Put these in the app's About / Legal screen, on the website, and in any download that
contains the models.

- **DINOv3 License, full text.** Section 1.b.i, quoted in full: "Distribution of DINO
  Materials, and any derivative works thereof, are subject to the terms of this
  Agreement. If you distribute or make the DINO Materials, or any derivative works
  thereof, available to a third party, you may only do so under the terms of this
  Agreement and you shall provide a copy of this Agreement with any such DINO
  Materials." A public product makes the DINO Materials "available to a third party",
  so a copy of the agreement ships with it.
  - **No "Built with DINOv3" display requirement.** I checked the DINOv3 License text
    (`LICENSE.md` at github.com/facebookresearch/dinov3@6876159, "Last Updated:
    August 19, 2025") for "Built with", "display", "prominent", "attribution" and
    "notice". None of those words appear, and section 1.b.i says nothing about
    branding. A prominent "Built with ..." label is a requirement of Meta's Llama
    licenses, not this one. The only acknowledgement clause is 1.b.ii, and it covers
    research publications only. Caveat: the click-through text on the gated Hugging
    Face page couldn't be read from this environment. If it differs from the GitHub
    `LICENSE.md`, the Hugging Face text governs, so re-check it when the deployment
    account accepts the license.
- **BigCode OpenRAIL-M v1**: a statement that StarVector is a modification of a BigCode
  OpenRAIL-M model, with a link to the license. Whether the full license text must ship
  as well is not confirmed: the license text itself is on Hugging Face, which this
  environment can't reach, and only the BigCode explainer page was read. Ship the full
  text anyway. It costs nothing and removes the question.
- **MIT and Apache-2.0 notices** for TRELLIS.2, o-voxel, CuMesh, FlexGEMM, BiRefNet,
  RF-DETR-Seg, VTracer, SigLIP, StarVector code, PyTorch3D, XFeat and XFeat-LighterGlue
  (desktop app), and MediaPipe Magic Touch with the MediaPipe Tasks library (Android
  app). List each one in
  `THIRD_PARTY_NOTICES.md` when its code or weights are vendored or bundled. MIT needs
  the copyright and permission notice. Apache-2.0 needs the license text and any
  `NOTICE` file.

## 3. Engineering conditions

- **TRELLIS.2:** replace nvdiffrast in the GLB texture bake and drop nvdiffrec before
  the 3D tier ships ([issue #2](https://github.com/MartinMontero/UniversalSpatialBridge/issues/2)).
  CI enforces the deny list.
- **BiRefNet:** load checkpoints from `ZhengPeng7/` only. Third-party re-uploads need
  their own registry entry. Prefer V1, because V2 brings in DINOv3 and its conditions.
- **DINOv3:** it is gated on Hugging Face, so the deployment's HF account has to accept
  the license before workers can download it.
- **Sanctions screening:** because of DINOv3 section 1.b.v, the 3D tier must not be
  served to users in sanctioned jurisdictions. Apply the same geo/sanctions block the
  payment provider uses.

## 4. Residual risks on record (not blockers)

- BiRefNet's training data (DIS5K) and its ImageNet-pretrained backbones carry their
  own commercial-use caveats, which the author has flagged. This is common to most
  vision models trained on public datasets.
- XFeat and LighterGlue were trained on public datasets (MegaDepth, synthetic warps of
  COCO images) whose own terms the Apache-2.0 weight licence does not address. Same kind
  of risk as BiRefNet's.
- MediaPipe Magic Touch's model card names entertainment as its primary intended use
  and rules out human-life-critical decisions. Cutting out objects for pasting fits.
