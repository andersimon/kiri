# Models to know about

Looked up on December 30, 2026. kiri cannot run either of them yet. The short version of both is in `rigs.json` (`known`), which the studio shows under "Rented machine…". Nothing there rents, sends or spends.

## Qwen Image 3.5, picture editing

- fal.ai, `alibaba/qwen-image-3.5/edit`: <https://fal.ai/models/alibaba/qwen-image-3.5/edit>
- Edits by text from 1 to 10 reference pictures ("image 1", "image 2", in the order given), up to 2048x2048 in total pixels.
- `background: "transparent"` gives an alpha channel (png or webp). It cannot be combined with `consistent_edit`, which keeps what is outside the edit.
- Seed 0 to 2147483647. 1 to 6 pictures a request.
- Price: $0.008 for each picture that goes in; $0.012 for each picture that comes out up to 2,250,000 pixels, $0.024 above.
- Good for: the first and last pictures of a shot, the same character from several references, cut-out layers.
- Licence: not known. The weights are not published, as far as could be found.

## MAGI-2 SN-QTIP-LDLQ-258

- Hugging Face, `mesmertech/MAGI-2-SN-QTIP-LDLQ-258`: <https://huggingface.co/mesmertech/MAGI-2-SN-QTIP-LDLQ-258>
- Published on December 30, 2026 by the maker of ComfyUI-MAGI2Wrapper ("mesmerlord" on GitHub).
- A compressed MAGI-2 (482B) that makes picture and sound together, from text or a first picture.
- Size: its files on Hugging Face add up to 144.8 GiB (155.4 GB). Its page still says 147.9 to 159.4 GiB.
- Memory: by its page, which nobody here has tried, it fits whole in 2 x RTX PRO 6000 (192 GiB) or 4 x L40S (192 GiB).
- The wrapper's branch `feat/multi-gpu-parallel` splits it over 2, 4 or 8 NVIDIA cards inside ordinary ComfyUI (node "MAGI-2 Multi-GPU"; 3 or 6 step down to 2 or 4). With less memory it reads from the SSD, more slowly. <https://github.com/mesmerlord/ComfyUI-MAGI2Wrapper/tree/feat/multi-gpu-parallel>
- Licence: **non-commercial only** (MAGI Model Community License). Business use, also of what it makes, needs a written licence from Sand AI.
- It is not the MAGI-2-preview already in the catalogue, which is Apache-2.0.
- Why kiri cannot run it: it needs several cards, and the rental code rents one.
