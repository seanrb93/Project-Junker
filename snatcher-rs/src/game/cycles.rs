//! What each translated routine's time is charged at, in sixteenths of a cycle: measured on the original code (the
//! oracle on the verify-oracle branch, MEASURE=1), as the routine's own cycles per call, less its delay loops, over the
//! translation's bus accesses per call. A routine that makes no accesses is charged per call. Those the measurement
//! never saw cost 8 cycles per bus access; one set by hand says so.

use crate::hw::{Cost, DEFAULT_COST};

/// part of HINT_PALETTE_SPLIT, see PARTS
pub const HINT_CRAM_STREAM: Cost = Cost { access: 141, call: 0 };

pub const BOOT_STATE: Cost = Cost { access: 320, call: 0 };
pub const CLEAR_LIST: Cost = Cost { access: 180, call: 0 };
pub const CLEAR_OVERLAY_VARS: Cost = Cost { access: 260, call: 0 };
pub const CLEAR_PALETTE_BUFFERS: Cost = Cost { access: 244, call: 0 };
pub const CLEAR_SPRITE_BUFFER: Cost = Cost { access: 243, call: 0 };
pub const CLEAR_SYS_VARS: Cost = Cost { access: 244, call: 0 };
pub const CMD_12: Cost = Cost { access: 352, call: 0 };
/// By hand, not measured: 172 cycles a call (mostly saving registers) and 21 an access. The measured average, all of it
/// on the accesses, put the reads of the sound request's count and number 8 times too far apart (780 cycles for 92; now
/// 170), and a new request between them loses the sound effect.
pub const COMMAND_POLL: Cost = Cost { access: 336, call: 2752 };
pub const CRAM_CLEAR: Cost = Cost { access: 354, call: 0 };
pub const D0_ENTRY: Cost = Cost { access: 341, call: 0 };
pub const D1_ENTRY: Cost = Cost { access: 341, call: 0 };
pub const D2_ENTRY: Cost = Cost { access: 344, call: 0 };
pub const D400: Cost = DEFAULT_COST;
pub const D48E: Cost = Cost { access: 282, call: 0 };
pub const D4AC: Cost = Cost { access: 94, call: 0 };
pub const D4C0: Cost = Cost { access: 128, call: 160 };
pub const D4C4: Cost = Cost { access: 478, call: 0 };
pub const D4DC: Cost = Cost { access: 572, call: 0 };
pub const D504: Cost = Cost { access: 528, call: 0 };
pub const D540: Cost = DEFAULT_COST;
pub const D548: Cost = Cost { access: 976, call: 0 };
pub const D572: Cost = Cost { access: 597, call: 0 };
pub const D59C: Cost = DEFAULT_COST;
pub const D5BE: Cost = Cost { access: 330, call: 0 };
pub const D5CC: Cost = Cost { access: 229, call: 0 };
pub const D5FE: Cost = Cost { access: 437, call: 0 };
pub const D7B2: Cost = Cost { access: 251, call: 0 };
pub const D7EA: Cost = Cost { access: 2048, call: 32 };
pub const DE42: Cost = Cost { access: 177, call: 0 };
pub const DECOMPRESS_TO_VRAM: Cost = Cost { access: 561, call: 0 };
pub const DF14: Cost = Cost { access: 186, call: 0 };
pub const DF52: Cost = Cost { access: 623, call: 0 };
pub const DF86: Cost = Cost { access: 1162, call: 0 };
pub const DFD6: Cost = Cost { access: 378, call: 0 };
pub const DFF6: Cost = Cost { access: 935, call: 0 };
pub const DISPLAY_OFF: Cost = Cost { access: 230, call: 0 };
pub const DISPLAY_ON: Cost = Cost { access: 272, call: 0 };
pub const DRIVER_FRAME: Cost = Cost { access: 486, call: 0 };
pub const E046: Cost = Cost { access: 240, call: 0 };
pub const E06A: Cost = Cost { access: 1600, call: 0 };
pub const E08A: Cost = Cost { access: 352, call: 0 };
pub const E0A0: Cost = Cost { access: 332, call: 0 };
pub const E0CC: Cost = Cost { access: 1136, call: 0 };
pub const E0F8: Cost = Cost { access: 2048, call: 892 };
pub const E120: Cost = Cost { access: 654, call: 0 };
pub const E136: Cost = Cost { access: 393, call: 0 };
pub const E1A0: Cost = Cost { access: 575, call: 0 };
pub const E1DC: Cost = DEFAULT_COST;
pub const E206: Cost = Cost { access: 330, call: 0 };
pub const E22A: Cost = Cost { access: 351, call: 0 };
pub const E242: Cost = Cost { access: 384, call: 0 };
pub const E26C: Cost = Cost { access: 800, call: 0 };
pub const E292: Cost = Cost { access: 384, call: 0 };
pub const E2AE: Cost = Cost { access: 352, call: 0 };
pub const E2C6: Cost = Cost { access: 384, call: 0 };
pub const E2DA: Cost = Cost { access: 384, call: 0 };
pub const E2EE: Cost = Cost { access: 341, call: 0 };
pub const E2FE: Cost = Cost { access: 800, call: 0 };
pub const E30A: Cost = Cost { access: 272, call: 0 };
pub const E31A: Cost = Cost { access: 128, call: 288 };
pub const E322: Cost = Cost { access: 249, call: 0 };
pub const E34E: Cost = Cost { access: 470, call: 0 };
pub const E41A: Cost = Cost { access: 285, call: 0 };
pub const E4A0: Cost = Cost { access: 183, call: 0 };
pub const E4B4: Cost = Cost { access: 831, call: 0 };
pub const E4EE: Cost = Cost { access: 277, call: 0 };
pub const E528: Cost = Cost { access: 268, call: 0 };
pub const E576: Cost = Cost { access: 209, call: 0 };
pub const E598: Cost = Cost { access: 324, call: 0 };
pub const E5C6: Cost = Cost { access: 345, call: 0 };
pub const E61A: Cost = Cost { access: 442, call: 0 };
pub const E67E: Cost = Cost { access: 348, call: 0 };
pub const E6A2: Cost = Cost { access: 300, call: 0 };
pub const E6AC: Cost = Cost { access: 297, call: 0 };
pub const E6CE: Cost = Cost { access: 425, call: 0 };
pub const E70E: Cost = Cost { access: 469, call: 0 };
pub const E750: Cost = DEFAULT_COST;
pub const E7A8: Cost = Cost { access: 590, call: 0 };
pub const E7FA: Cost = Cost { access: 255, call: 0 };
pub const E806: Cost = Cost { access: 201, call: 0 };
pub const E81A: Cost = Cost { access: 314, call: 0 };
pub const E846: Cost = Cost { access: 551, call: 0 };
pub const E880: Cost = Cost { access: 265, call: 0 };
pub const E8C6: Cost = Cost { access: 441, call: 0 };
pub const E8F2: Cost = Cost { access: 253, call: 0 };
pub const E93C: Cost = Cost { access: 205, call: 0 };
pub const E986: Cost = DEFAULT_COST;
pub const E9DC: Cost = Cost { access: 268, call: 0 };
pub const EA88: Cost = Cost { access: 482, call: 0 };
pub const EB28: Cost = Cost { access: 319, call: 0 };
pub const EB5A: Cost = DEFAULT_COST;
pub const EB96: Cost = DEFAULT_COST;
pub const EBE6: Cost = DEFAULT_COST;
pub const EC0E: Cost = DEFAULT_COST;
pub const EC12: Cost = DEFAULT_COST;
pub const EC5A: Cost = Cost { access: 320, call: 0 };
pub const ED28: Cost = Cost { access: 456, call: 0 };
pub const EEA0: Cost = Cost { access: 216, call: 0 };
pub const EEB6: Cost = Cost { access: 176, call: 0 };
pub const EFFECT_RUN: Cost = Cost { access: 443, call: 0 };
pub const EFFECTS_FRAME: Cost = Cost { access: 777, call: 0 };
pub const EFFECTS_RUN: Cost = Cost { access: 422, call: 0 };
pub const F15F18: Cost = Cost { access: 372, call: 0 };
pub const F160BA: Cost = Cost { access: 481, call: 0 };
pub const F16128: Cost = Cost { access: 398, call: 0 };
pub const F161F4: Cost = Cost { access: 64, call: 0 };
pub const F162E0: Cost = Cost { access: 474, call: 0 };
pub const F16364: Cost = Cost { access: 640, call: 0 };
pub const F165DE: Cost = Cost { access: 64, call: 0 };
pub const F1661A: Cost = Cost { access: 179, call: 0 };
pub const F16672: Cost = Cost { access: 2048, call: 958 };
pub const F16682: Cost = Cost { access: 351, call: 0 };
pub const F16800: Cost = Cost { access: 230, call: 0 };
pub const F16870: Cost = Cost { access: 656, call: 0 };
pub const F16892: Cost = Cost { access: 524, call: 0 };
pub const F16920: Cost = DEFAULT_COST;
pub const F16974: Cost = Cost { access: 128, call: 736 };
pub const F16984: Cost = Cost { access: 543, call: 0 };
pub const F1699A: Cost = Cost { access: 716, call: 0 };
pub const F16A30: Cost = Cost { access: 128, call: 891 };
pub const F16A3E: Cost = Cost { access: 617, call: 0 };
pub const F16A64: Cost = Cost { access: 128, call: 736 };
pub const F16A6E: Cost = Cost { access: 717, call: 0 };
pub const F16A8E: Cost = Cost { access: 646, call: 0 };
pub const F16ACA: Cost = Cost { access: 802, call: 0 };
pub const F16B14: Cost = Cost { access: 383, call: 0 };
pub const F16B80: Cost = Cost { access: 284, call: 0 };
pub const F16BE2: Cost = Cost { access: 773, call: 0 };
pub const F16C32: Cost = Cost { access: 865, call: 0 };
pub const F16C8E: Cost = DEFAULT_COST;
pub const F16C90: Cost = Cost { access: 474, call: 0 };
pub const F1761C: Cost = Cost { access: 408, call: 0 };
pub const F326: Cost = Cost { access: 128, call: 448 };
pub const F32C: Cost = Cost { access: 1696, call: 0 };
pub const F346: Cost = Cost { access: 128, call: 128 };
pub const F348: Cost = Cost { access: 336, call: 0 };
pub const F3B0: Cost = Cost { access: 191, call: 0 };
pub const F3D6: Cost = Cost { access: 234, call: 0 };
pub const F3F8: Cost = Cost { access: 740, call: 0 };
pub const F446: Cost = Cost { access: 446, call: 0 };
pub const F47C: Cost = Cost { access: 292, call: 0 };
pub const F560: Cost = Cost { access: 206, call: 0 };
pub const F5E8: Cost = Cost { access: 530, call: 0 };
pub const F68E: Cost = Cost { access: 316, call: 0 };
pub const F696: Cost = Cost { access: 350, call: 0 };
pub const F7F0: Cost = Cost { access: 407, call: 0 };
pub const FD8C: Cost = Cost { access: 970, call: 0 };
pub const FD96: Cost = Cost { access: 207, call: 0 };
pub const FDD2: Cost = Cost { access: 773, call: 0 };
pub const FF98: Cost = DEFAULT_COST;
pub const FFA6: Cost = Cost { access: 240, call: 0 };
pub const FFAE: Cost = Cost { access: 240, call: 0 };
pub const FFB6: Cost = Cost { access: 240, call: 0 };
pub const FFBE: Cost = Cost { access: 160, call: 0 };
pub const FRAME_STATE_DISPATCH: Cost = Cost { access: 256, call: 0 };
pub const FS_CALL: Cost = Cost { access: 591, call: 0 };
pub const HANG_105D0: Cost = DEFAULT_COST;
pub const HINT_1016: Cost = DEFAULT_COST;
pub const HINT_1092: Cost = DEFAULT_COST;
pub const HINT_10D4: Cost = Cost { access: 824, call: 0 };
pub const HINT_1114: Cost = Cost { access: 754, call: 0 };
pub const HINT_1154: Cost = DEFAULT_COST;
pub const HINT_1194: Cost = Cost { access: 884, call: 0 };
pub const HINT_11F4: Cost = Cost { access: 798, call: 0 };
pub const HINT_123A: Cost = Cost { access: 757, call: 0 };
pub const HINT_CCE: Cost = Cost { access: 833, call: 0 };
pub const HINT_F4C: Cost = DEFAULT_COST;
pub const HINT_FA2: Cost = DEFAULT_COST;
pub const HINT_PALETTE_SPLIT: Cost = Cost { access: 995, call: 0 };
pub const HINT_SPLIT_11: Cost = Cost { access: 759, call: 0 };
pub const HINT_SPLIT_VAR: Cost = Cost { access: 677, call: 0 };
pub const HINT_STRIPS: Cost = Cost { access: 707, call: 0 };
pub const IO_INIT: Cost = Cost { access: 384, call: 0 };
pub const KONAMI_DISPATCH: Cost = Cost { access: 340, call: 0 };
pub const KONAMI_FADE1: Cost = Cost { access: 300, call: 0 };
pub const KONAMI_FADE_OUT: Cost = Cost { access: 861, call: 0 };
pub const KONAMI_HOLD: Cost = Cost { access: 336, call: 0 };
pub const KONAMI_LOGO_LOAD1: Cost = Cost { access: 597, call: 0 };
pub const KONAMI_LOGO_LOAD2: Cost = Cost { access: 351, call: 0 };
pub const KONAMI_SCROLL: Cost = Cost { access: 395, call: 0 };
pub const KONAMI_SWEEP: Cost = Cost { access: 332, call: 0 };
pub const KONAMI_SWEEP_COLOURS: Cost = Cost { access: 332, call: 0 };
pub const KONAMI_SWEEP_LINE0: Cost = Cost { access: 434, call: 0 };
pub const KONAMI_TEXT: Cost = Cost { access: 182, call: 0 };
pub const KONAMI_TEXT_WAIT: Cost = Cost { access: 457, call: 0 };
pub const KONAMI_WHITE: Cost = Cost { access: 300, call: 0 };
pub const LIST_CLEAR: Cost = Cost { access: 512, call: 0 };
pub const LIST_FIND_B: Cost = DEFAULT_COST;
pub const LIST_FIND_W: Cost = Cost { access: 673, call: 0 };
pub const LIST_GET: Cost = Cost { access: 535, call: 0 };
pub const LIST_GET_FROM_END: Cost = Cost { access: 480, call: 0 };
pub const LIST_GET_LAST: Cost = Cost { access: 416, call: 0 };
pub const LIST_POP: Cost = Cost { access: 390, call: 0 };
pub const LIST_POP_10778: Cost = Cost { access: 299, call: 0 };
pub const LIST_PUSH: Cost = Cost { access: 324, call: 0 };
pub const LIST_PUSH_10732: Cost = Cost { access: 324, call: 0 };
pub const LIST_PUSH_DROP: Cost = Cost { access: 366, call: 0 };
pub const LIST_STEP: Cost = Cost { access: 464, call: 0 };
pub const LIST_TRUNCATE: Cost = Cost { access: 528, call: 0 };
pub const LOAD_SOUND_DATA: Cost = Cost { access: 267, call: 0 };
pub const LZ_DECOMPRESS: Cost = Cost { access: 292, call: 0 };
pub const MAILBOX_FRAME: Cost = Cost { access: 180, call: 0 };
pub const MAIN_LOOP: Cost = Cost { access: 64, call: 0 };
pub const OP_16E08: Cost = Cost { access: 128, call: 320 };
pub const OP_16E12: Cost = Cost { access: 347, call: 0 };
pub const OP_16E52: Cost = Cost { access: 128, call: 1287 };
pub const OP_16E6E: Cost = Cost { access: 571, call: 0 };
pub const OP_16E96: Cost = DEFAULT_COST;
pub const OP_16EF0: Cost = Cost { access: 559, call: 0 };
pub const OP_16F4C: Cost = Cost { access: 619, call: 0 };
pub const OP_16F94: Cost = Cost { access: 545, call: 0 };
pub const OP_17018: Cost = Cost { access: 128, call: 832 };
pub const OP_1702C: Cost = Cost { access: 128, call: 256 };
pub const OP_1702E: Cost = Cost { access: 2048, call: 216 };
pub const OP_17078: Cost = Cost { access: 128, call: 1248 };
pub const OP_17090: Cost = Cost { access: 752, call: 0 };
pub const OP_170AA: Cost = Cost { access: 886, call: 0 };
pub const OP_170C4: Cost = Cost { access: 2048, call: 95 };
pub const OP_170FA: Cost = Cost { access: 700, call: 0 };
pub const OP_17150: Cost = Cost { access: 558, call: 0 };
pub const OP_171D2: Cost = Cost { access: 402, call: 0 };
pub const OP_1720C: Cost = Cost { access: 637, call: 0 };
pub const OP_17248: Cost = Cost { access: 887, call: 0 };
pub const OP_17266: Cost = Cost { access: 1283, call: 0 };
pub const OP_172C0: Cost = Cost { access: 540, call: 0 };
pub const OP_17300: Cost = Cost { access: 731, call: 0 };
pub const OP_17330: Cost = Cost { access: 408, call: 0 };
pub const OP_17358: Cost = Cost { access: 412, call: 0 };
pub const OP_17378: Cost = Cost { access: 485, call: 0 };
pub const OP_17394: Cost = Cost { access: 928, call: 0 };
pub const OP_173A4: Cost = Cost { access: 465, call: 0 };
pub const OP_173C0: Cost = Cost { access: 516, call: 0 };
pub const OP_173DC: Cost = Cost { access: 931, call: 0 };
pub const OP_173EC: Cost = Cost { access: 467, call: 0 };
pub const OP_17408: Cost = Cost { access: 928, call: 0 };
pub const OP_17418: Cost = Cost { access: 464, call: 0 };
pub const OP_17434: Cost = Cost { access: 928, call: 0 };
pub const OP_17444: Cost = Cost { access: 467, call: 0 };
pub const OP_17460: Cost = Cost { access: 514, call: 0 };
pub const OP_ADD: Cost = DEFAULT_COST;
pub const OP_AND: Cost = Cost { access: 487, call: 0 };
pub const OP_CC: Cost = Cost { access: 528, call: 0 };
pub const OP_CS: Cost = Cost { access: 521, call: 0 };
pub const OP_EQ: Cost = Cost { access: 522, call: 0 };
pub const OP_HI: Cost = Cost { access: 528, call: 0 };
pub const OP_IS_ZERO: Cost = Cost { access: 128, call: 1307 };
pub const OP_LS: Cost = Cost { access: 520, call: 0 };
pub const OP_OR: Cost = Cost { access: 484, call: 0 };
pub const OP_STORE: Cost = Cost { access: 710, call: 0 };
pub const OVERLAY_FRAME: Cost = Cost { access: 672, call: 0 };
pub const OVERLAY_INIT: Cost = Cost { access: 536, call: 0 };
pub const PAD_IDENTIFY: Cost = Cost { access: 361, call: 0 };
pub const PAD_READ: Cost = Cost { access: 386, call: 0 };
pub const PADS_DETECT: Cost = Cost { access: 1008, call: 0 };
pub const PALETTE_APPLY: Cost = Cost { access: 165, call: 0 };
pub const PALETTE_SELECT: Cost = Cost { access: 365, call: 0 };
pub const PALETTE_UPLOAD: Cost = Cost { access: 253, call: 0 };
pub const PLANE_B_C000: Cost = Cost { access: 576, call: 0 };
pub const PLANE_B_E000: Cost = DEFAULT_COST;
pub const PORT2_POSITION: Cost = DEFAULT_COST;
pub const PORT2_PULSE: Cost = DEFAULT_COST;
pub const PORT2_READ: Cost = DEFAULT_COST;
pub const QUEUE_SERVICE: Cost = Cost { access: 857, call: 0 };
pub const QUEUE_TRANSFER: Cost = Cost { access: 288, call: 0 };
pub const RASTER_FRAME_START: Cost = Cost { access: 326, call: 0 };
pub const RASTER_SETUP: Cost = Cost { access: 212, call: 0 };
pub const REG06_BIT3_CLEAR: Cost = DEFAULT_COST;
pub const REG06_BIT3_SET: Cost = DEFAULT_COST;
pub const ROUTINE_1062E: Cost = DEFAULT_COST;
pub const ROUTINE_10846: Cost = DEFAULT_COST;
pub const ROUTINE_10990: Cost = Cost { access: 670, call: 0 };
pub const RTS_ONLY: Cost = DEFAULT_COST;
pub const S14A52: Cost = Cost { access: 404, call: 0 };
pub const S14F12: Cost = Cost { access: 194, call: 0 };
pub const S14F70: Cost = Cost { access: 411, call: 0 };
pub const S1500E: Cost = Cost { access: 376, call: 0 };
pub const S1507A: Cost = Cost { access: 364, call: 0 };
pub const S150E8: Cost = Cost { access: 128, call: 192 };
pub const S1512E: Cost = DEFAULT_COST;
pub const S15130: Cost = Cost { access: 128, call: 2592 };
pub const S1513E: Cost = Cost { access: 128, call: 448 };
pub const S15140: Cost = Cost { access: 2015, call: 0 };
pub const S1518A: Cost = Cost { access: 520, call: 0 };
pub const S151B8: Cost = Cost { access: 395, call: 0 };
pub const S151D4: Cost = Cost { access: 1316, call: 0 };
pub const S15228: Cost = Cost { access: 444, call: 0 };
pub const S1530E: Cost = Cost { access: 805, call: 0 };
pub const S1535E: Cost = Cost { access: 530, call: 0 };
pub const S15420: Cost = Cost { access: 888, call: 0 };
pub const S15458: Cost = Cost { access: 864, call: 0 };
pub const S15466: Cost = Cost { access: 557, call: 0 };
pub const S154F8: Cost = Cost { access: 398, call: 0 };
pub const S15674: Cost = Cost { access: 561, call: 0 };
pub const S156E6: Cost = Cost { access: 947, call: 0 };
pub const S1573C: Cost = Cost { access: 656, call: 0 };
pub const S15898: Cost = Cost { access: 260, call: 0 };
pub const S158A0: Cost = Cost { access: 250, call: 0 };
pub const S158FE: Cost = Cost { access: 1033, call: 0 };
pub const S15922: Cost = Cost { access: 1260, call: 0 };
pub const S159DE: Cost = Cost { access: 651, call: 0 };
pub const S15BA6: Cost = DEFAULT_COST;
pub const S15BB8: Cost = Cost { access: 305, call: 0 };
pub const S15D8A: Cost = Cost { access: 1313, call: 0 };
pub const S15E24: Cost = Cost { access: 370, call: 0 };
pub const S15E50: Cost = Cost { access: 323, call: 0 };
pub const S15E90: Cost = Cost { access: 463, call: 0 };
pub const S15EB4: Cost = Cost { access: 1026, call: 0 };
pub const S_10CBE: Cost = Cost { access: 715, call: 0 };
pub const S_10E5A: Cost = Cost { access: 323, call: 0 };
pub const S_10F3C: Cost = Cost { access: 1357, call: 0 };
pub const S_10F5C: Cost = Cost { access: 128, call: 192 };
pub const S_10F62: Cost = Cost { access: 112, call: 0 };
pub const S_10F84: Cost = Cost { access: 635, call: 0 };
pub const S_10F90: Cost = Cost { access: 616, call: 0 };
pub const S_11004: Cost = Cost { access: 80, call: 0 };
pub const S_11078: Cost = Cost { access: 603, call: 0 };
pub const S_110B0: Cost = Cost { access: 432, call: 0 };
pub const S_11150: Cost = Cost { access: 885, call: 0 };
pub const S_112B2: Cost = Cost { access: 1233, call: 0 };
pub const S_1130A: Cost = Cost { access: 119, call: 0 };
pub const S_113A0: Cost = Cost { access: 421, call: 0 };
pub const S_1144A: Cost = Cost { access: 128, call: 352 };
pub const S_11496: Cost = Cost { access: 723, call: 0 };
pub const S_11684: Cost = Cost { access: 2048, call: 233 };
pub const S_11808: Cost = Cost { access: 536, call: 0 };
pub const S_118D4: Cost = Cost { access: 1051, call: 0 };
pub const S_1194A: Cost = Cost { access: 109, call: 0 };
pub const S_11966: Cost = Cost { access: 110, call: 0 };
pub const S_119C8: Cost = DEFAULT_COST;
pub const S_119E0: Cost = Cost { access: 781, call: 0 };
pub const S_11A64: Cost = Cost { access: 1280, call: 0 };
pub const S_11A94: Cost = Cost { access: 128, call: 1280 };
pub const S_11AA8: Cost = Cost { access: 2048, call: 9291 };
pub const S_11B26: Cost = Cost { access: 676, call: 0 };
pub const S_11B50: Cost = DEFAULT_COST;
pub const S_11B7A: Cost = Cost { access: 427, call: 0 };
pub const S_11B86: Cost = Cost { access: 493, call: 0 };
pub const S_11BDE: Cost = Cost { access: 128, call: 960 };
pub const S_11BEE: Cost = DEFAULT_COST;
pub const S_11C10: Cost = DEFAULT_COST;
pub const S_11C30: Cost = Cost { access: 462, call: 0 };
pub const S_11CB0: Cost = Cost { access: 424, call: 0 };
pub const S_11D62: Cost = Cost { access: 397, call: 0 };
pub const S_11DCE: Cost = Cost { access: 113, call: 0 };
pub const S_11E56: Cost = Cost { access: 128, call: 1088 };
pub const SAT_FIRST_CLEAR_BE00: Cost = Cost { access: 256, call: 0 };
pub const SAT_FIRST_CLEAR_FE00: Cost = Cost { access: 256, call: 0 };
pub const SAVE_BUFFER_TO_MAILBOX: Cost = Cost { access: 64, call: 0 };
pub const SAVE_INFO_TO_MAILBOX: Cost = Cost { access: 74, call: 0 };
pub const SCREEN_RESET_BOOT: Cost = Cost { access: 2048, call: 960 };
pub const SCREEN_RESET_GAME: Cost = Cost { access: 2048, call: 1120 };
pub const SCREEN_SETUP_A: Cost = Cost { access: 305, call: 0 };
pub const SCREEN_SETUP_B: Cost = Cost { access: 294, call: 0 };
pub const SCREEN_SETUP_BOOT: Cost = Cost { access: 305, call: 0 };
pub const SCROLL_UPLOAD: Cost = Cost { access: 251, call: 0 };
pub const SEGA_DISPATCH: Cost = Cost { access: 256, call: 0 };
pub const SEGA_DONE: Cost = Cost { access: 341, call: 0 };
pub const SEGA_LOAD: Cost = Cost { access: 416, call: 0 };
pub const SEGA_SETUP: Cost = Cost { access: 262, call: 0 };
pub const SLOT_D404: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D40A: Cost = DEFAULT_COST;
pub const SLOT_D410: Cost = DEFAULT_COST;
pub const SLOT_D416: Cost = DEFAULT_COST;
pub const SLOT_D41C: Cost = DEFAULT_COST;
pub const SLOT_D422: Cost = DEFAULT_COST;
pub const SLOT_D428: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D42E: Cost = DEFAULT_COST;
pub const SLOT_D434: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D43A: Cost = DEFAULT_COST;
pub const SLOT_D440: Cost = DEFAULT_COST;
pub const SLOT_D446: Cost = DEFAULT_COST;
pub const SLOT_D44C: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D452: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D458: Cost = DEFAULT_COST;
pub const SLOT_D45E: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D464: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D46A: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D470: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D476: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D47C: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D482: Cost = Cost { access: 128, call: 192 };
pub const SLOT_D488: Cost = DEFAULT_COST;
pub const SOUND_COMMAND: Cost = Cost { access: 511, call: 0 };
pub const SOUND_INIT: Cost = Cost { access: 350, call: 0 };
pub const SP_INIT: Cost = Cost { access: 244, call: 0 };
pub const SP_INT2: Cost = Cost { access: 379, call: 0 };
pub const SP_MAIN: Cost = Cost { access: 127, call: 0 };
pub const SPRITES_UPLOAD: Cost = Cost { access: 216, call: 0 };
pub const STATE0_SEGA: Cost = Cost { access: 476, call: 0 };
pub const STATE1_KONAMI: Cost = Cost { access: 885, call: 0 };
pub const STATE2_ENTER_GAME: Cost = Cost { access: 179, call: 0 };
pub const STATE3_GAME: Cost = Cost { access: 128, call: 448 };
pub const STATE_TICK: Cost = Cost { access: 499, call: 0 };
pub const SUB_12030: Cost = Cost { access: 331, call: 0 };
pub const SUB_12042: Cost = Cost { access: 266, call: 0 };
pub const SUB_1204E: Cost = DEFAULT_COST;
pub const SUB_1205C: Cost = DEFAULT_COST;
pub const SUB_1208E: Cost = Cost { access: 256, call: 0 };
pub const SUB_120B2: Cost = Cost { access: 256, call: 0 };
pub const SUB_120CE: Cost = Cost { access: 250, call: 0 };
pub const SUB_120E8: Cost = Cost { access: 409, call: 0 };
pub const SUB_12152: Cost = Cost { access: 213, call: 0 };
pub const SUB_12168: Cost = Cost { access: 318, call: 0 };
pub const SUB_1220C: Cost = Cost { access: 282, call: 0 };
pub const SUB_12322: Cost = Cost { access: 364, call: 0 };
pub const SUB_123B2: Cost = Cost { access: 1984, call: 0 };
pub const SUB_12400: Cost = Cost { access: 431, call: 0 };
pub const SUB_12516: Cost = DEFAULT_COST;
pub const SUB_1254E: Cost = Cost { access: 395, call: 0 };
pub const SUB_1259C: Cost = DEFAULT_COST;
pub const SUB_125F2: Cost = Cost { access: 328, call: 0 };
pub const SUB_1263C: Cost = Cost { access: 423, call: 0 };
pub const SUB_12698: Cost = DEFAULT_COST;
pub const SUB_126A8: Cost = DEFAULT_COST;
pub const SUB_12712: Cost = DEFAULT_COST;
pub const SUB_1274A: Cost = DEFAULT_COST;
pub const SUB_12884: Cost = Cost { access: 2048, call: 6400 };
pub const SUB_1289E: Cost = Cost { access: 423, call: 0 };
pub const SUB_128DE: Cost = Cost { access: 795, call: 0 };
pub const SUB_1291A: Cost = Cost { access: 320, call: 0 };
pub const SUB_12920: Cost = Cost { access: 698, call: 0 };
pub const SUB_12948: Cost = Cost { access: 353, call: 0 };
pub const SUB_129A0: Cost = Cost { access: 390, call: 0 };
pub const SUB_12A0C: Cost = Cost { access: 355, call: 0 };
pub const SUB_12A72: Cost = Cost { access: 1037, call: 0 };
pub const SUB_12AB4: Cost = DEFAULT_COST;
pub const SUB_12AD2: Cost = Cost { access: 379, call: 0 };
pub const SUB_12AF0: Cost = DEFAULT_COST;
pub const SUB_12B2E: Cost = Cost { access: 255, call: 0 };
pub const SUB_12B46: Cost = Cost { access: 399, call: 0 };
pub const SUB_12BD2: Cost = Cost { access: 760, call: 0 };
pub const SUB_12C1E: Cost = Cost { access: 256, call: 0 };
pub const SUB_12C66: Cost = Cost { access: 816, call: 0 };
pub const SUB_12C82: Cost = DEFAULT_COST;
pub const SUB_12CA4: Cost = Cost { access: 128, call: 320 };
pub const SUB_12CA8: Cost = Cost { access: 1000, call: 0 };
pub const SUB_12CD2: Cost = Cost { access: 128, call: 672 };
pub const SUB_12CDA: Cost = Cost { access: 544, call: 0 };
pub const SUB_12CEC: Cost = DEFAULT_COST;
pub const SUB_12CF0: Cost = Cost { access: 238, call: 0 };
pub const SUB_12D1E: Cost = Cost { access: 393, call: 0 };
pub const SUB_12D9A: Cost = Cost { access: 378, call: 0 };
pub const SUB_12DD0: Cost = Cost { access: 296, call: 0 };
pub const SUB_12DE2: Cost = Cost { access: 349, call: 0 };
pub const SUB_12E2C: Cost = Cost { access: 871, call: 0 };
pub const SUB_12E40: Cost = Cost { access: 283, call: 0 };
pub const SUB_12E66: Cost = Cost { access: 404, call: 0 };
pub const SUB_12EC8: Cost = Cost { access: 506, call: 0 };
pub const SUB_12FF6: Cost = Cost { access: 444, call: 0 };
pub const SUB_13052: Cost = Cost { access: 256, call: 0 };
pub const SUB_13072: Cost = Cost { access: 438, call: 0 };
pub const SUB_130DE: Cost = Cost { access: 358, call: 0 };
pub const SUB_1310A: Cost = Cost { access: 299, call: 0 };
pub const SUB_1312E: Cost = Cost { access: 282, call: 0 };
pub const SUB_13150: Cost = Cost { access: 420, call: 0 };
pub const SUB_1398E: Cost = Cost { access: 113, call: 0 };
pub const SUB_13D1C: Cost = Cost { access: 113, call: 0 };
pub const SUB_13DEC: Cost = Cost { access: 266, call: 0 };
pub const SUB_13E0A: Cost = Cost { access: 113, call: 0 };
pub const SUB_13FAA: Cost = Cost { access: 716, call: 0 };
pub const SUB_13FC6: Cost = Cost { access: 629, call: 0 };
pub const SUB_1449A: Cost = Cost { access: 437, call: 0 };
pub const SUBSTATE_NEXT: Cost = Cost { access: 256, call: 0 };
pub const TEXT_13CD8: Cost = DEFAULT_COST;
pub const TEXT_CLEAR: Cost = Cost { access: 357, call: 0 };
pub const TEXT_CLEAR_AREA: Cost = Cost { access: 176, call: 0 };
pub const TEXT_START: Cost = Cost { access: 307, call: 0 };
pub const TEXT_TICK: Cost = Cost { access: 752, call: 0 };
pub const TRANSFER_LIST: Cost = Cost { access: 111, call: 0 };
pub const TRANSFER_RAM: Cost = Cost { access: 592, call: 0 };
pub const TRANSFER_WORD_RAM: Cost = Cost { access: 1061, call: 0 };
pub const VDP_APPLY_MODE2: Cost = Cost { access: 352, call: 0 };
pub const VDP_INIT: Cost = Cost { access: 222, call: 0 };
pub const VINT: Cost = Cost { access: 346, call: 0 };
pub const VRAM_CLEAR_LOW: Cost = Cost { access: 407, call: 0 };
pub const VRAM_CLEAR_PATTERNS: Cost = Cost { access: 412, call: 0 };
pub const VRAM_CLEAR_PATTERNS_SMALL: Cost = Cost { access: 409, call: 0 };
pub const VRAM_CLEAR_PLANE_C000: Cost = Cost { access: 407, call: 0 };
pub const VRAM_CLEAR_PLANE_C000_BIG: Cost = Cost { access: 413, call: 0 };
pub const VRAM_CLEAR_PLANE_E000: Cost = Cost { access: 410, call: 0 };
pub const VRAM_CLEAR_PLANE_E000_BIG: Cost = Cost { access: 423, call: 0 };
pub const VRAM_CLEAR_SAT_B800: Cost = Cost { access: 369, call: 0 };
pub const VRAM_CLEAR_SAT_F800: Cost = Cost { access: 385, call: 0 };
pub const VSRAM_CLEAR: Cost = Cost { access: 288, call: 0 };
pub const WHITE_PALETTE: Cost = Cost { access: 347, call: 0 };
pub const Y16_ENTRY: Cost = Cost { access: 331, call: 0 };

/// Parts of routines with a path of their own, timed apart from the rest (in the original, where they start): the
/// function charged, its start, and whether that's the main CPU's.
pub const PARTS: &[(&str, u32, bool)] = &[("hint_cram_stream", 0xFF0C6C, true)];

/// Every routine table entry: its name, the function it runs, and whether that's the main CPU's.
pub const ENTRIES: &[(&str, &str, bool)] = &[
    ("frame_state_dispatch", "frame_state_dispatch", true),
    ("state0_sega", "state0_sega", true),
    ("state1_konami", "state1_konami", true),
    ("state2_enter_game", "state2_enter_game", true),
    ("state3_game", "state3_game", true),
    ("sega_dispatch", "sega_dispatch", true),
    ("sega_setup", "sega_setup", true),
    ("substate_next", "substate_next", true),
    ("sega_load", "sega_load", true),
    ("sega_done", "sega_done", true),
    ("konami_dispatch", "konami_dispatch", true),
    ("konami_text", "konami_text", true),
    ("konami_text_wait", "konami_text_wait", true),
    ("konami_logo_load1", "konami_logo_load1", true),
    ("konami_logo_load2", "konami_logo_load2", true),
    ("konami_sweep", "konami_sweep", true),
    ("konami_fade1", "konami_fade1", true),
    ("konami_scroll", "konami_scroll", true),
    ("konami_sweep_colours", "konami_sweep_colours", true),
    ("konami_sweep_line0", "konami_sweep_line0", true),
    ("konami_white", "konami_white", true),
    ("konami_hold", "konami_hold", true),
    ("konami_fade_out", "konami_fade_out", true),
    ("clear_sys_vars", "clear_sys_vars", true),
    ("clear_overlay_vars", "clear_overlay_vars", true),
    ("clear_palette_buffers", "clear_palette_buffers", true),
    ("clear_sprite_buffer", "clear_sprite_buffer", true),
    ("pads_detect", "pads_detect", true),
    ("pad_read", "pad_read", true),
    ("io_init", "io_init", true),
    ("pad_identify", "pad_identify", true),
    ("reg06_bit3_set", "reg06_bit3_set", true),
    ("reg06_bit3_clear", "reg06_bit3_clear", true),
    ("vdp_init", "vdp_init", true),
    ("vsram_clear", "vsram_clear", true),
    ("vram_clear_sat_f800", "vram_clear_sat_f800", true),
    ("sat_first_clear_fe00", "sat_first_clear_fe00", true),
    ("vram_clear_sat_b800", "vram_clear_sat_b800", true),
    ("sat_first_clear_be00", "sat_first_clear_be00", true),
    ("cram_clear", "cram_clear", true),
    ("vram_clear_patterns_small", "vram_clear_patterns_small", true),
    ("vram_clear_plane_e000_big", "vram_clear_plane_e000_big", true),
    ("vram_clear_plane_c000_big", "vram_clear_plane_c000_big", true),
    ("vram_clear_patterns", "vram_clear_patterns", true),
    ("vram_clear_low", "vram_clear_low", true),
    ("vram_clear_plane_e000", "vram_clear_plane_e000", true),
    ("vram_clear_plane_c000", "vram_clear_plane_c000", true),
    ("display_on", "display_on", true),
    ("display_off", "display_off", true),
    ("vdp_apply_mode2", "vdp_apply_mode2", true),
    ("queue_transfer", "queue_transfer", true),
    ("lz_decompress", "lz_decompress", true),
    ("effect_run", "effect_run", true),
    ("mailbox_frame", "mailbox_frame", true),
    ("save_buffer_to_mailbox", "save_buffer_to_mailbox", true),
    ("save_info_to_mailbox", "save_info_to_mailbox", true),
    ("effects_frame", "effects_frame", true),
    ("effects_run", "effects_run", true),
    ("scroll_upload", "scroll_upload", true),
    ("vint", "vint", true),
    ("raster_frame_start", "raster_frame_start", true),
    ("raster_setup", "raster_setup", true),
    ("hint_palette_split", "hint_palette_split", true),
    ("hint_cce", "hint_cce", true),
    ("hint_strips", "hint_strips", true),
    ("hint_split_var", "hint_split_var", true),
    ("hint_split_11", "hint_split_11", true),
    ("hint_f4c", "hint_f4c", true),
    ("hint_fa2", "hint_fa2", true),
    ("hint_1016", "hint_1016", true),
    ("hint_1092", "hint_1092", true),
    ("hint_10d4", "hint_10d4", true),
    ("hint_1114", "hint_1114", true),
    ("hint_1154", "hint_1154", true),
    ("hint_1194", "hint_1194", true),
    ("hint_11f4", "hint_11f4", true),
    ("hint_123a", "hint_123a", true),
    ("overlay_init", "overlay_init", true),
    ("overlay_frame", "overlay_frame", true),
    ("driver_frame", "driver_frame", true),
    ("command_poll", "command_poll", true),
    ("sound_command", "sound_command", true),
    ("queue_service", "queue_service", true),
    ("load_sound_data", "load_sound_data", true),
    ("white_palette", "white_palette", true),
    ("port2_read", "port2_read", true),
    ("port2_pulse", "port2_pulse", true),
    ("port2_position", "port2_position", true),
    ("screen_setup_boot", "screen_setup_boot", true),
    ("screen_setup_a", "screen_setup_a", true),
    ("screen_setup_b", "screen_setup_b", true),
    ("plane_b_c000", "plane_b_c000", true),
    ("plane_b_e000", "plane_b_e000", true),
    ("screen_reset_game", "screen_reset_game", true),
    ("screen_reset_boot", "screen_reset_boot", true),
    ("sprites_upload", "sprites_upload", true),
    ("transfer_word_ram", "transfer_word_ram", true),
    ("transfer_ram", "transfer_ram", true),
    ("transfer_list", "transfer_list", true),
    ("decompress_to_vram", "decompress_to_vram", true),
    ("palette_select", "palette_select", true),
    ("palette_apply", "palette_apply", true),
    ("palette_upload", "palette_upload", true),
    ("d400", "d400", false),
    ("slot_d404", "slot_d404", false),
    ("slot_d40a", "slot_d40a", false),
    ("slot_d410", "slot_d410", false),
    ("slot_d416", "slot_d416", false),
    ("slot_d41c", "slot_d41c", false),
    ("slot_d422", "slot_d422", false),
    ("slot_d428", "slot_d428", false),
    ("slot_d42e", "slot_d42e", false),
    ("slot_d434", "slot_d434", false),
    ("slot_d43a", "slot_d43a", false),
    ("slot_d440", "slot_d440", false),
    ("slot_d446", "slot_d446", false),
    ("slot_d44c", "slot_d44c", false),
    ("slot_d452", "slot_d452", false),
    ("slot_d458", "slot_d458", false),
    ("slot_d45e", "slot_d45e", false),
    ("slot_d464", "slot_d464", false),
    ("slot_d46a", "slot_d46a", false),
    ("slot_d470", "slot_d470", false),
    ("slot_d476", "slot_d476", false),
    ("slot_d47c", "slot_d47c", false),
    ("slot_d482", "slot_d482", false),
    ("slot_d488", "slot_d488", false),
    ("d48e", "d48e", false),
    ("d4ac", "d4ac", false),
    ("d4c0", "d4c0", false),
    ("d4c4", "d4c4", false),
    ("d4dc", "d4dc", false),
    ("d504", "d504", false),
    ("d540", "d540", false),
    ("d548", "d548", false),
    ("d572", "d572", false),
    ("d59c", "d59c", false),
    ("d5be", "d5be", false),
    ("d5cc", "d5cc", false),
    ("d5fe", "d5fe", false),
    ("d7b2", "d7b2", false),
    ("d7ea", "d7ea", false),
    ("de42", "de42", false),
    ("df14", "df14", false),
    ("df52", "df52", false),
    ("df86", "df86", false),
    ("dfd6", "dfd6", false),
    ("dff6", "dff6", false),
    ("e046", "e046", false),
    ("e06a", "e06a", false),
    ("e08a", "e08a", false),
    ("e0a0", "e0a0", false),
    ("e0cc", "e0cc", false),
    ("e0f8", "e0f8", false),
    ("e120", "e120", false),
    ("e136", "e136", false),
    ("e1a0", "e1a0", false),
    ("e1dc", "e1dc", false),
    ("e206", "e206", false),
    ("e22a", "e22a", false),
    ("e242", "e242", false),
    ("e26c", "e26c", false),
    ("e292", "e292", false),
    ("e2ae", "e2ae", false),
    ("e2c6", "e2c6", false),
    ("e2da", "e2da", false),
    ("e2ee", "e2ee", false),
    ("e2fe", "e2fe", false),
    ("e30a", "e30a", false),
    ("e31a", "e31a", false),
    ("e322", "e322", false),
    ("e34e", "e34e", false),
    ("e41a", "e41a", false),
    ("e4a0", "e4a0", false),
    ("e4b4", "e4b4", false),
    ("e4ee", "e4ee", false),
    ("e528", "e528", false),
    ("e576", "e576", false),
    ("e598", "e598", false),
    ("e5c6", "e5c6", false),
    ("e61a", "e61a", false),
    ("e67e", "e67e", false),
    ("e6a2", "e6a2", false),
    ("e6ac", "e6ac", false),
    ("e6ce", "e6ce", false),
    ("e70e", "e70e", false),
    ("e750", "e750", false),
    ("e7a8", "e7a8", false),
    ("e7fa", "e7fa", false),
    ("e806", "e806", false),
    ("e81a", "e81a", false),
    ("e846", "e846", false),
    ("e880", "e880", false),
    ("e8c6", "e8c6", false),
    ("e8f2", "e8f2", false),
    ("e93c", "e93c", false),
    ("e986", "e986", false),
    ("e9dc", "e9dc", false),
    ("ea88", "ea88", false),
    ("eb28", "eb28", false),
    ("eb58", "rts_only", false),
    ("eb5a", "eb5a", false),
    ("eb94", "rts_only", false),
    ("eb96", "eb96", false),
    ("ebe4", "rts_only", false),
    ("ebe6", "ebe6", false),
    ("ec0c", "rts_only", false),
    ("ec0e", "ec0e", false),
    ("ec12", "ec12", false),
    ("ec58", "rts_only", false),
    ("ec5a", "ec5a", false),
    ("ed24", "rts_only", false),
    ("ed26", "rts_only", false),
    ("ed28", "ed28", false),
    ("eea0", "eea0", false),
    ("eeb6", "eeb6", false),
    ("f326", "f326", false),
    ("f32c", "f32c", false),
    ("f346", "f346", false),
    ("f348", "f348", false),
    ("f3b0", "f3b0", false),
    ("f3d6", "f3d6", false),
    ("f3f8", "f3f8", false),
    ("f446", "f446", false),
    ("f47c", "f47c", false),
    ("f560", "f560", false),
    ("f5e8", "f5e8", false),
    ("f68e", "f68e", false),
    ("f696", "f696", false),
    ("f7f0", "f7f0", false),
    ("fbba", "rts_only", false),
    ("fd8c", "fd8c", false),
    ("fd96", "fd96", false),
    ("fdd2", "fdd2", false),
    ("ff98", "ff98", false),
    ("ffa6", "ffa6", false),
    ("ffae", "ffae", false),
    ("ffb6", "ffb6", false),
    ("ffbe", "ffbe", false),
    ("list_step", "list_step", false),
    ("clear_list", "clear_list", false),
    ("hang_105d0", "hang_105d0", false),
    ("routine_1062e", "routine_1062e", false),
    ("list_push_drop", "list_push_drop", false),
    ("list_push_10732", "list_push_10732", false),
    ("list_pop_10778", "list_pop_10778", false),
    ("list_find_w", "list_find_w", false),
    ("list_find_b", "list_find_b", false),
    ("list_get", "list_get", false),
    ("list_get_from_end", "list_get_from_end", false),
    ("list_get_last", "list_get_last", false),
    ("list_push", "list_push", false),
    ("list_pop", "list_pop", false),
    ("list_truncate", "list_truncate", false),
    ("list_clear", "list_clear", false),
    ("routine_10846", "routine_10846", false),
    ("routine_10990", "routine_10990", false),
    ("s_10cbe", "s_10cbe", false),
    ("s_10e5a", "s_10e5a", false),
    ("s_10f3c", "s_10f3c", false),
    ("s_10f5c", "s_10f5c", false),
    ("s_10f62", "s_10f62", false),
    ("s_10f84", "s_10f84", false),
    ("s_10f90", "s_10f90", false),
    ("s_11004", "s_11004", false),
    ("s_11078", "s_11078", false),
    ("s_110b0", "s_110b0", false),
    ("s_11150", "s_11150", false),
    ("s_112b2", "s_112b2", false),
    ("s_1130a", "s_1130a", false),
    ("s_113a0", "s_113a0", false),
    ("s_1144a", "s_1144a", false),
    ("s_11496", "s_11496", false),
    ("s_11684", "s_11684", false),
    ("s_11808", "s_11808", false),
    ("s_118d4", "s_118d4", false),
    ("s_1194a", "s_1194a", false),
    ("s_11966", "s_11966", false),
    ("s_119c8", "s_119c8", false),
    ("s_119e0", "s_119e0", false),
    ("s_11a64", "s_11a64", false),
    ("s_11a94", "s_11a94", false),
    ("s_11aa8", "s_11aa8", false),
    ("s_11b26", "s_11b26", false),
    ("s_11b50", "s_11b50", false),
    ("s_11b7a", "s_11b7a", false),
    ("s_11b86", "s_11b86", false),
    ("s_11bde", "s_11bde", false),
    ("s_11bee", "s_11bee", false),
    ("s_11c10", "s_11c10", false),
    ("s_11c30", "s_11c30", false),
    ("s_11cb0", "s_11cb0", false),
    ("s_11d62", "s_11d62", false),
    ("s_11dce", "s_11dce", false),
    ("s_11e56", "s_11e56", false),
    ("sub_12030", "sub_12030", false),
    ("sub_12042", "sub_12042", false),
    ("sub_1204e", "sub_1204e", false),
    ("sub_1205c", "sub_1205c", false),
    ("sub_1208e", "sub_1208e", false),
    ("sub_120b2", "sub_120b2", false),
    ("sub_120ce", "sub_120ce", false),
    ("sub_120e8", "sub_120e8", false),
    ("sub_12152", "sub_12152", false),
    ("sub_12168", "sub_12168", false),
    ("sub_1220c", "sub_1220c", false),
    ("sub_12322", "sub_12322", false),
    ("sub_123b2", "sub_123b2", false),
    ("sub_12400", "sub_12400", false),
    ("sub_12516", "sub_12516", false),
    ("sub_1254e", "sub_1254e", false),
    ("sub_1259c", "sub_1259c", false),
    ("sub_125f2", "sub_125f2", false),
    ("sub_1263c", "sub_1263c", false),
    ("sub_12698", "sub_12698", false),
    ("sub_126a8", "sub_126a8", false),
    ("sub_12712", "sub_12712", false),
    ("sub_1274a", "sub_1274a", false),
    ("sub_12884", "sub_12884", false),
    ("sub_1289e", "sub_1289e", false),
    ("sub_128de", "sub_128de", false),
    ("sub_1291a", "sub_1291a", false),
    ("sub_12920", "sub_12920", false),
    ("sub_12948", "sub_12948", false),
    ("sub_129a0", "sub_129a0", false),
    ("sub_12a0c", "sub_12a0c", false),
    ("sub_12a72", "sub_12a72", false),
    ("sub_12ab4", "sub_12ab4", false),
    ("sub_12ad2", "sub_12ad2", false),
    ("sub_12af0", "sub_12af0", false),
    ("sub_12b2e", "sub_12b2e", false),
    ("sub_12b46", "sub_12b46", false),
    ("sub_12bd2", "sub_12bd2", false),
    ("sub_12c1e", "sub_12c1e", false),
    ("sub_12c66", "sub_12c66", false),
    ("sub_12c82", "sub_12c82", false),
    ("sub_12ca4", "sub_12ca4", false),
    ("sub_12ca8", "sub_12ca8", false),
    ("sub_12cd2", "sub_12cd2", false),
    ("sub_12cda", "sub_12cda", false),
    ("sub_12cec", "sub_12cec", false),
    ("sub_12cf0", "sub_12cf0", false),
    ("sub_12d1e", "sub_12d1e", false),
    ("sub_12d9a", "sub_12d9a", false),
    ("sub_12dd0", "sub_12dd0", false),
    ("sub_12de2", "sub_12de2", false),
    ("sub_12e2c", "sub_12e2c", false),
    ("sub_12e40", "sub_12e40", false),
    ("sub_12e66", "sub_12e66", false),
    ("sub_12ec8", "sub_12ec8", false),
    ("sub_12ff6", "sub_12ff6", false),
    ("sub_13052", "sub_13052", false),
    ("sub_13072", "sub_13072", false),
    ("sub_130de", "sub_130de", false),
    ("sub_1310a", "sub_1310a", false),
    ("sub_1312e", "sub_1312e", false),
    ("sub_13150", "sub_13150", false),
    ("state_tick", "state_tick", false),
    ("sub_1398e", "sub_1398e", false),
    ("text_tick", "text_tick", false),
    ("text_13cd8", "text_13cd8", false),
    ("sub_13d1c", "sub_13d1c", false),
    ("text_clear", "text_clear", false),
    ("text_clear_area", "text_clear_area", false),
    ("text_start", "text_start", false),
    ("sub_13dec", "sub_13dec", false),
    ("sub_13e0a", "sub_13e0a", false),
    ("sub_13faa", "sub_13faa", false),
    ("sub_13fc6", "sub_13fc6", false),
    ("sub_1449a", "sub_1449a", false),
    ("s14a52", "s14a52", false),
    ("s14f12", "s14f12", false),
    ("s14f70", "s14f70", false),
    ("s1500e", "s1500e", false),
    ("s1507a", "s1507a", false),
    ("s150e8", "s150e8", false),
    ("s1530e_slot", "s1530e", false),
    ("s154f8_slot", "s154f8", false),
    ("s15eb4_slot", "s15eb4", false),
    ("s1513e_slot", "s1513e", false),
    ("s15140_slot", "s15140", false),
    ("s15130_slot", "s15130", false),
    ("s1512e_slot1", "s1512e", false),
    ("s1512e_slot2", "s1512e", false),
    ("s1512e", "s1512e", false),
    ("s15130", "s15130", false),
    ("s1513e", "s1513e", false),
    ("s15140", "s15140", false),
    ("s1518a", "s1518a", false),
    ("s151b8", "s151b8", false),
    ("s151d4", "s151d4", false),
    ("s15228", "s15228", false),
    ("s1530e", "s1530e", false),
    ("s1535e", "s1535e", false),
    ("s15420", "s15420", false),
    ("s15458", "s15458", false),
    ("s15466", "s15466", false),
    ("s154f8", "s154f8", false),
    ("s15674", "s15674", false),
    ("s156e6", "s156e6", false),
    ("s1573c", "s1573c", false),
    ("s15898", "s15898", false),
    ("s158a0", "s158a0", false),
    ("s158fe", "s158fe", false),
    ("s15922", "s15922", false),
    ("s159de", "s159de", false),
    ("s15ba6", "s15ba6", false),
    ("s15bb8", "s15bb8", false),
    ("s15d8a", "s15d8a", false),
    ("s15e24", "s15e24", false),
    ("s15e50", "s15e50", false),
    ("s15e90", "s15e90", false),
    ("s15eb4", "s15eb4", false),
    ("f15f18", "f15f18", false),
    ("f160ba", "f160ba", false),
    ("f16128", "f16128", false),
    ("f161f4", "f161f4", false),
    ("f162e0", "f162e0", false),
    ("f16364", "f16364", false),
    ("f165de", "f165de", false),
    ("f1661a", "f1661a", false),
    ("f16672", "f16672", false),
    ("f16682", "f16682", false),
    ("main_loop", "main_loop", false),
    ("f16800", "f16800", false),
    ("f16870", "f16870", false),
    ("f16892", "f16892", false),
    ("f16920", "f16920", false),
    ("f16974", "f16974", false),
    ("f16984", "f16984", false),
    ("f1699a", "f1699a", false),
    ("f16a30", "f16a30", false),
    ("f16a3e", "f16a3e", false),
    ("f16a64", "f16a64", false),
    ("f16a6e", "f16a6e", false),
    ("f16a8e", "f16a8e", false),
    ("f16aca", "f16aca", false),
    ("f16b14", "f16b14", false),
    ("f16b80", "f16b80", false),
    ("f16be2", "f16be2", false),
    ("f16c32", "f16c32", false),
    ("f16c8e", "f16c8e", false),
    ("f16c90", "f16c90", false),
    ("op_16e08", "op_16e08", false),
    ("op_16e12", "op_16e12", false),
    ("op_16e52", "op_16e52", false),
    ("op_16e6e", "op_16e6e", false),
    ("op_16e96", "op_16e96", false),
    ("op_16ef0", "op_16ef0", false),
    ("op_16f4c", "op_16f4c", false),
    ("op_16f94", "op_16f94", false),
    ("op_17018", "op_17018", false),
    ("op_1702c", "op_1702c", false),
    ("op_1702e", "op_1702e", false),
    ("op_17078", "op_17078", false),
    ("op_17090", "op_17090", false),
    ("op_170aa", "op_170aa", false),
    ("op_170c4", "op_170c4", false),
    ("op_170fa", "op_170fa", false),
    ("op_17150", "op_17150", false),
    ("op_171d2", "op_171d2", false),
    ("op_1720c", "op_1720c", false),
    ("op_17248", "op_17248", false),
    ("op_17266", "op_17266", false),
    ("op_172c0", "op_172c0", false),
    ("op_17300", "op_17300", false),
    ("op_17330", "op_17330", false),
    ("op_17358", "op_17358", false),
    ("op_17378", "op_17378", false),
    ("op_17394", "op_17394", false),
    ("op_173a4", "op_173a4", false),
    ("op_173c0", "op_173c0", false),
    ("op_173dc", "op_173dc", false),
    ("op_173ec", "op_173ec", false),
    ("op_17408", "op_17408", false),
    ("op_17418", "op_17418", false),
    ("op_17434", "op_17434", false),
    ("op_17444", "op_17444", false),
    ("op_17460", "op_17460", false),
    ("f1761c", "f1761c", false),
    ("cmd_12", "cmd_12", false),
    ("op_add", "op_add", false),
    ("op_and", "op_and", false),
    ("op_or", "op_or", false),
    ("op_is_zero", "op_is_zero", false),
    ("op_eq", "op_eq", false),
    ("op_cc", "op_cc", false),
    ("op_hi", "op_hi", false),
    ("op_ls", "op_ls", false),
    ("op_cs", "op_cs", false),
    ("op_store", "op_store", false),
    ("d0_entry", "d0_entry", false),
    ("d1_entry", "d1_entry", false),
    ("d2_entry", "d2_entry", false),
    ("y16_entry", "y16_entry", false),
    ("sp_init", "sp_init", false),
    ("sp_main", "sp_main", false),
    ("sp_int2", "sp_int2", false),
    ("boot_state", "boot_state", false),
    ("fs_call", "fs_call", false),
    ("fs_call_slot", "fs_call", false),
    ("sound_init", "sound_init", false),
];
