# cloud-gpu

Optional cloud inference workers (HD matting, semantic SVG, image-to-3D, structured
OCR). The plan targets Modal; that account is a paid item and is not set up. Keep the
worker code provider-neutral so it can run locally on a GPU box or move to another
host without rewrites.

Every model used here must be listed and approved in `compliance/model-registry.toml`.
The license check in CI fails on unlisted or denied models.
