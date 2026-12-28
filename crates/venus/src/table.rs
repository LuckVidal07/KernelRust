// Gerado por ferramentas/gerar_vulkan.py. Não edite.
// Derivado do protocolo Venus do virglrenderer (Copyright 2020 Google LLC, licença MIT)
// e do registro do Vulkan (Copyright The Khronos Group Inc., licença Apache-2.0 ou MIT),
// versão 1.4.307.

use crate::codec::{Command, Count, Elem, Shape, Struct, When, f};

pub static STRUCTS: [Struct; 471] = [
    // 0: VkInstanceCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(143)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Texts(Count::Field(32, 4)), Elem::Blank), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Texts(Count::Field(48, 4)), Elem::Blank)], partial: &[], next: &[], next_partial: &[] },
    // 1: VkPhysicalDeviceFeatures
    Struct { size: 220, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4)), f(136, Shape::One, Elem::Word(4)), f(140, Shape::One, Elem::Word(4)), f(144, Shape::One, Elem::Word(4)), f(148, Shape::One, Elem::Word(4)), f(152, Shape::One, Elem::Word(4)), f(156, Shape::One, Elem::Word(4)), f(160, Shape::One, Elem::Word(4)), f(164, Shape::One, Elem::Word(4)), f(168, Shape::One, Elem::Word(4)), f(172, Shape::One, Elem::Word(4)), f(176, Shape::One, Elem::Word(4)), f(180, Shape::One, Elem::Word(4)), f(184, Shape::One, Elem::Word(4)), f(188, Shape::One, Elem::Word(4)), f(192, Shape::One, Elem::Word(4)), f(196, Shape::One, Elem::Word(4)), f(200, Shape::One, Elem::Word(4)), f(204, Shape::One, Elem::Word(4)), f(208, Shape::One, Elem::Word(4)), f(212, Shape::One, Elem::Word(4)), f(216, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 2: VkFormatProperties
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 3: VkImageFormatProperties
    Struct { size: 32, chain: false, full: &[f(0, Shape::One, Elem::Struct(144)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8))], partial: &[f(0, Shape::One, Elem::Partial(144))], next: &[], next_partial: &[] },
    // 4: VkPhysicalDeviceProperties
    Struct { size: 824, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::Fixed(256), Elem::Word(1)), f(276, Shape::Fixed(16), Elem::Word(1)), f(296, Shape::One, Elem::Struct(145)), f(800, Shape::One, Elem::Struct(146))], partial: &[f(296, Shape::One, Elem::Partial(145)), f(800, Shape::One, Elem::Partial(146))], next: &[], next_partial: &[] },
    // 5: VkQueueFamilyProperties
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Struct(144))], partial: &[f(12, Shape::One, Elem::Partial(144))], next: &[], next_partial: &[] },
    // 6: VkPhysicalDeviceMemoryProperties
    Struct { size: 520, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::Fixed(32), Elem::Struct(147)), f(260, Shape::One, Elem::Word(4)), f(264, Shape::Fixed(16), Elem::Struct(148))], partial: &[f(4, Shape::Fixed(32), Elem::Partial(147)), f(264, Shape::Fixed(16), Elem::Partial(148))], next: &[], next_partial: &[] },
    // 7: VkDeviceCreateInfo
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(149)), f(32, Shape::One, Elem::Word(4)).when(When::Never), f(40, Shape::Texts(Count::Field(32, 4)), Elem::Blank).when(When::Never), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Texts(Count::Field(48, 4)), Elem::Blank), f(64, Shape::Ptr, Elem::Struct(1))], partial: &[], next: &[(1000295001, 150), (1000295000, 151), (1000059000, 68), (1000120000, 152), (1000053001, 153), (1000070001, 154), (1000083000, 155), (1000175000, 156), (1000156004, 157), (1000145001, 158), (1000148000, 159), (1000392000, 160), (1000138000, 161), (1000413000, 162), (1000470000, 163), (1000545000, 164), (1000562000, 165), (1000063000, 166), (1000082000, 167), (1000261000, 168), (1000388000, 169), (1000161001, 170), (1000207000, 171), (1000177000, 172), (1000081001, 173), (1000211000, 174), (1000180000, 175), (1000260000, 176), (1000273000, 177), (1000190002, 178), (1000028000, 179), (1000201000, 180), (1000203000, 181), (1000150013, 182), (1000347000, 183), (1000348013, 184), (1000386000, 185), (1000221000, 186), (1000253000, 187), (1000102000, 188), (1000257000, 189), (1000244000, 190), (1000108000, 191), (1000066000, 192), (1000252000, 193), (1000181000, 194), (1000265000, 195), (1000251000, 196), (1000241000, 197), (1000356000, 198), (1000276000, 199), (1000281000, 200), (1000225002, 201), (1000259000, 202), (1000297000, 203), (49, 204), (51, 205), (53, 206), (55, 207), (1000287002, 208), (1000411000, 209), (1000267000, 210), (1000377000, 211), (1000455000, 212), (1000325000, 213), (1000323000, 214), (1000286000, 215), (1000335000, 216), (1000336000, 217), (1000340000, 218), (1000234000, 219), (1000226003, 220), (1000215000, 221), (1000393000, 222), (1000418000, 223), (1000524000, 224), (1000495000, 225), (1000351000, 226), (1000355000, 227), (1000582000, 228), (1000352000, 229), (1000558000, 230), (1000381000, 231), (1000314007, 232), (1000270000, 233), (1000382000, 234), (1000465000, 235), (1000376000, 236), (1000466000, 237), (1000330000, 238), (1000254000, 239), (1000280000, 240), (1000044003, 241), (1000391000, 242), (1000342000, 243), (1000320000, 244), (1000451000, 245), (1000422000, 246), (1000068001, 247), (1000339000, 248), (1000421000, 249), (1000498000, 250), (1000499000, 251), (1000283000, 252), (1000481000, 253), (1000434000, 254), (1000416000, 255), (1000544000, 256), (1000528000, 257), (1000232000, 258), (1000235000, 259), (1000564000, 260)], next_partial: &[] },
    // 8: VkExtensionProperties
    Struct { size: 260, chain: false, full: &[f(0, Shape::Fixed(256), Elem::Word(1)), f(256, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 9: VkLayerProperties
    Struct { size: 520, chain: false, full: &[f(0, Shape::Fixed(256), Elem::Word(1)), f(256, Shape::One, Elem::Word(4)), f(260, Shape::One, Elem::Word(4)), f(264, Shape::Fixed(256), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 10: VkSubmitInfo
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Object), f(56, Shape::One, Elem::Word(4)), f(64, Shape::Array(Count::Field(56, 4)), Elem::Id)], partial: &[], next: &[(1000060005, 261), (1000145000, 262), (1000207003, 263)], next_partial: &[] },
    // 11: VkMemoryAllocateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000072002, 264), (1000060000, 265), (1000127001, 266), (1000257003, 267), (1000384002, 268)], next_partial: &[] },
    // 12: VkMappedMemoryRange
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 13: VkMemoryRequirements
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 14: VkSparseImageMemoryRequirements
    Struct { size: 48, chain: false, full: &[f(0, Shape::One, Elem::Struct(15)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(8))], partial: &[f(0, Shape::One, Elem::Partial(15))], next: &[], next_partial: &[] },
    // 15: VkSparseImageFormatProperties
    Struct { size: 20, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Struct(144)), f(16, Shape::One, Elem::Word(4))], partial: &[f(4, Shape::One, Elem::Partial(144))], next: &[], next_partial: &[] },
    // 16: VkBindSparseInfo
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(269)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(270)), f(64, Shape::One, Elem::Word(4)), f(72, Shape::Array(Count::Field(64, 4)), Elem::Struct(271)), f(80, Shape::One, Elem::Word(4)), f(88, Shape::Array(Count::Field(80, 4)), Elem::Id)], partial: &[], next: &[(1000060006, 272), (1000207003, 263)], next_partial: &[] },
    // 17: VkFenceCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000113000, 273)], next_partial: &[] },
    // 18: VkSemaphoreCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000077000, 274), (1000207002, 275)], next_partial: &[] },
    // 19: VkEventCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 20: VkQueryPoolCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 21: VkBufferCreateInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)).when(When::Is(36, 1)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Word(4)).when(When::Is(36, 1))], partial: &[], next: &[(1000470006, 276), (1000072000, 277), (1000257002, 278), (1000244002, 279)], next_partial: &[] },
    // 22: VkBufferViewCreateInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(8))], partial: &[], next: &[(1000470006, 276)], next_partial: &[] },
    // 23: VkImageCreateInfo
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Struct(144)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)).when(When::Is(60, 1)), f(72, Shape::Array(Count::Field(64, 4)), Elem::Word(4)).when(When::Is(60, 1)), f(80, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000072001, 280), (1000147000, 281), (1000158003, 282), (1000158004, 283), (1000246000, 284)], next_partial: &[] },
    // 24: VkImageSubresource
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 25: VkSubresourceLayout
    Struct { size: 40, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 26: VkImageViewCreateInfo
    Struct { size: 80, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Struct(285)), f(56, Shape::One, Elem::Struct(51))], partial: &[], next: &[(1000117002, 286), (1000418001, 287), (1000156001, 288), (1000391001, 289)], next_partial: &[] },
    // 27: VkShaderModuleCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::Array(Count::Quarter(24, 8)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 28: VkPipelineCacheCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::Array(Count::Field(24, 8)), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 29: VkGraphicsPipelineCreateInfo
    Struct { size: 144, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(290)), f(32, Shape::Ptr, Elem::Struct(291)), f(40, Shape::Ptr, Elem::Struct(292)), f(48, Shape::Ptr, Elem::Struct(293)), f(56, Shape::Ptr, Elem::Struct(294)), f(64, Shape::Ptr, Elem::Struct(295)), f(72, Shape::Ptr, Elem::Struct(296)), f(80, Shape::Ptr, Elem::Struct(297)), f(88, Shape::Ptr, Elem::Struct(298)), f(96, Shape::Ptr, Elem::Struct(299)), f(104, Shape::One, Elem::Id), f(112, Shape::One, Elem::Id), f(120, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Id).when(When::Has(16, 4)), f(136, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000470005, 300), (1000290000, 301), (1000192000, 302), (1000226001, 303), (1000044002, 304), (1000320002, 305), (1000068000, 306), (1000232001, 124), (1000232002, 125)], next_partial: &[] },
    // 30: VkComputePipelineCreateInfo
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Struct(290)), f(72, Shape::One, Elem::Id), f(80, Shape::One, Elem::Id).when(When::Has(16, 4)), f(88, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000470005, 300), (1000192000, 302), (1000068000, 306)], next_partial: &[] },
    // 31: VkPipelineLayoutCreateInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(307))], partial: &[], next: &[], next_partial: &[] },
    // 32: VkSamplerCreateInfo
    Struct { size: 80, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000156001, 288), (1000130001, 308), (1000287000, 309), (1000411001, 310)], next_partial: &[] },
    // 33: VkDescriptorSetLayoutCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(311))], partial: &[], next: &[(1000161000, 312), (1000351002, 313)], next_partial: &[] },
    // 34: VkDescriptorPoolCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(314))], partial: &[], next: &[(1000138003, 315), (1000351002, 313)], next_partial: &[] },
    // 35: VkDescriptorSetAllocateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Id)], partial: &[], next: &[(1000161003, 316)], next_partial: &[] },
    // 36: VkWriteDescriptorSet
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(317)).when(When::OneOf(36, 1 << 0 | 1 << 1 | 1 << 2 | 1 << 3 | 1 << 10)), f(48, Shape::Array(Count::Field(32, 4)), Elem::Struct(318)).when(When::OneOf(36, 0xf << 6)), f(56, Shape::Array(Count::Field(32, 4)), Elem::Id).when(When::OneOf(36, 1 << 4 | 1 << 5))], partial: &[], next: &[(1000138002, 319), (1000150007, 320)], next_partial: &[] },
    // 37: VkCopyDescriptorSet
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 38: VkFramebufferCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Id).when(When::Lacks(16, 1)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000108001, 321)], next_partial: &[] },
    // 39: VkRenderPassCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(322)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(323)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(324))], partial: &[], next: &[(1000053000, 325), (1000117001, 326)], next_partial: &[] },
    // 40: VkExtent2D
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 41: VkCommandPoolCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 42: VkCommandBufferAllocateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 43: VkCommandBufferBeginInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(327))], partial: &[], next: &[(1000060004, 328)], next_partial: &[] },
    // 44: VkViewport
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 45: VkRect2D
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Struct(329)), f(8, Shape::One, Elem::Struct(40))], partial: &[f(0, Shape::One, Elem::Partial(329)), f(8, Shape::One, Elem::Partial(40))], next: &[], next_partial: &[] },
    // 46: VkBufferCopy
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 47: VkImageCopy
    Struct { size: 68, chain: false, full: &[f(0, Shape::One, Elem::Struct(330)), f(16, Shape::One, Elem::Struct(331)), f(28, Shape::One, Elem::Struct(330)), f(44, Shape::One, Elem::Struct(331)), f(56, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 48: VkImageBlit
    Struct { size: 80, chain: false, full: &[f(0, Shape::One, Elem::Struct(330)), f(16, Shape::Fixed(2), Elem::Struct(331)), f(40, Shape::One, Elem::Struct(330)), f(56, Shape::Fixed(2), Elem::Struct(331))], partial: &[], next: &[], next_partial: &[] },
    // 49: VkBufferImageCopy
    Struct { size: 56, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Struct(330)), f(32, Shape::One, Elem::Struct(331)), f(44, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 50: VkClearColorValue
    Struct { size: 16, chain: false, full: &[f(0, Shape::Const(2), Elem::Blank), f(0, Shape::Fixed(4), Elem::Word(4))], partial: &[f(0, Shape::Const(2), Elem::Blank), f(0, Shape::Fixed(4), Elem::Word(4))], next: &[], next_partial: &[] },
    // 51: VkImageSubresourceRange
    Struct { size: 20, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 52: VkClearDepthStencilValue
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 53: VkClearAttachment
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Struct(332))], partial: &[], next: &[], next_partial: &[] },
    // 54: VkClearRect
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Struct(45)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 55: VkImageResolve
    Struct { size: 68, chain: false, full: &[f(0, Shape::One, Elem::Struct(330)), f(16, Shape::One, Elem::Struct(331)), f(28, Shape::One, Elem::Struct(330)), f(44, Shape::One, Elem::Struct(331)), f(56, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 56: VkMemoryBarrier
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 57: VkBufferMemoryBarrier
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(8))], partial: &[], next: &[(1000453000, 333)], next_partial: &[] },
    // 58: VkImageMemoryBarrier
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Id), f(48, Shape::One, Elem::Struct(51))], partial: &[], next: &[(1000143000, 121), (1000453000, 333)], next_partial: &[] },
    // 59: VkRenderPassBeginInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Struct(45)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(332))], partial: &[], next: &[(1000060003, 334), (1000143001, 335), (1000108003, 336)], next_partial: &[] },
    // 60: VkBindBufferMemoryInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[(1000060013, 337), (1000545002, 338)], next_partial: &[] },
    // 61: VkBindImageMemoryInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[(1000060014, 339), (1000156002, 340), (1000545002, 338)], next_partial: &[] },
    // 62: VkPhysicalDeviceGroupProperties
    Struct { size: 288, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Fixed(32), Elem::New), f(280, Shape::One, Elem::Word(4))], partial: &[f(24, Shape::Fixed(32), Elem::Object)], next: &[], next_partial: &[] },
    // 63: VkImageMemoryRequirementsInfo2
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[(1000156003, 341)], next_partial: &[] },
    // 64: VkMemoryRequirements2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(13))], partial: &[f(16, Shape::One, Elem::Partial(13))], next: &[], next_partial: &[(1000127000, 342)] },
    // 65: VkBufferMemoryRequirementsInfo2
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 66: VkImageSparseMemoryRequirementsInfo2
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 67: VkSparseImageMemoryRequirements2
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Struct(14))], partial: &[f(16, Shape::One, Elem::Partial(14))], next: &[], next_partial: &[] },
    // 68: VkPhysicalDeviceFeatures2
    Struct { size: 240, chain: true, full: &[f(16, Shape::One, Elem::Struct(1))], partial: &[f(16, Shape::One, Elem::Partial(1))], next: &[(1000295000, 151), (1000120000, 152), (1000053001, 153), (1000083000, 155), (1000175000, 156), (1000156004, 157), (1000145001, 158), (1000148000, 159), (1000392000, 160), (1000138000, 161), (1000413000, 162), (1000470000, 163), (1000545000, 164), (1000562000, 165), (1000063000, 166), (1000082000, 167), (1000261000, 168), (1000388000, 169), (1000161001, 170), (1000207000, 171), (1000177000, 172), (1000081001, 173), (1000211000, 174), (1000180000, 175), (1000260000, 176), (1000273000, 177), (1000190002, 178), (1000028000, 179), (1000201000, 180), (1000203000, 181), (1000150013, 182), (1000347000, 183), (1000348013, 184), (1000386000, 185), (1000221000, 186), (1000253000, 187), (1000102000, 188), (1000257000, 189), (1000244000, 190), (1000108000, 191), (1000066000, 192), (1000252000, 193), (1000181000, 194), (1000265000, 195), (1000251000, 196), (1000241000, 197), (1000356000, 198), (1000276000, 199), (1000281000, 200), (1000225002, 201), (1000259000, 202), (1000297000, 203), (49, 204), (51, 205), (53, 206), (55, 207), (1000287002, 208), (1000411000, 209), (1000267000, 210), (1000377000, 211), (1000455000, 212), (1000325000, 213), (1000323000, 214), (1000286000, 215), (1000335000, 216), (1000336000, 217), (1000340000, 218), (1000234000, 219), (1000226003, 220), (1000215000, 221), (1000393000, 222), (1000418000, 223), (1000524000, 224), (1000495000, 225), (1000351000, 226), (1000355000, 227), (1000582000, 228), (1000352000, 229), (1000558000, 230), (1000381000, 231), (1000314007, 232), (1000270000, 233), (1000382000, 234), (1000465000, 235), (1000376000, 236), (1000466000, 237), (1000330000, 238), (1000254000, 239), (1000280000, 240), (1000044003, 241), (1000391000, 242), (1000342000, 243), (1000320000, 244), (1000451000, 245), (1000422000, 246), (1000068001, 247), (1000339000, 248), (1000421000, 249), (1000498000, 250), (1000499000, 251), (1000283000, 252), (1000481000, 253), (1000434000, 254), (1000416000, 255), (1000544000, 256), (1000528000, 257), (1000232000, 258), (1000235000, 259), (1000564000, 260)], next_partial: &[(1000295000, 151), (1000120000, 152), (1000053001, 153), (1000083000, 155), (1000175000, 156), (1000156004, 157), (1000145001, 158), (1000148000, 159), (1000392000, 160), (1000138000, 161), (1000413000, 162), (1000470000, 163), (1000545000, 164), (1000562000, 165), (1000063000, 166), (1000082000, 167), (1000261000, 168), (1000388000, 169), (1000161001, 170), (1000207000, 171), (1000177000, 172), (1000081001, 173), (1000211000, 174), (1000180000, 175), (1000260000, 176), (1000273000, 177), (1000190002, 178), (1000028000, 179), (1000201000, 180), (1000203000, 181), (1000150013, 182), (1000347000, 183), (1000348013, 184), (1000386000, 185), (1000221000, 186), (1000253000, 187), (1000102000, 188), (1000257000, 189), (1000244000, 190), (1000108000, 191), (1000066000, 192), (1000252000, 193), (1000181000, 194), (1000265000, 195), (1000251000, 196), (1000241000, 197), (1000356000, 198), (1000276000, 199), (1000281000, 200), (1000225002, 201), (1000259000, 202), (1000297000, 203), (49, 204), (51, 205), (53, 206), (55, 207), (1000287002, 208), (1000411000, 209), (1000267000, 210), (1000377000, 211), (1000455000, 212), (1000325000, 213), (1000323000, 214), (1000286000, 215), (1000335000, 216), (1000336000, 217), (1000340000, 218), (1000234000, 219), (1000226003, 220), (1000215000, 221), (1000393000, 222), (1000418000, 223), (1000524000, 224), (1000495000, 225), (1000351000, 226), (1000355000, 227), (1000582000, 228), (1000352000, 229), (1000558000, 230), (1000381000, 231), (1000314007, 232), (1000270000, 233), (1000382000, 234), (1000465000, 235), (1000376000, 236), (1000466000, 237), (1000330000, 238), (1000254000, 239), (1000280000, 240), (1000044003, 241), (1000391000, 242), (1000342000, 243), (1000320000, 244), (1000451000, 245), (1000422000, 246), (1000068001, 247), (1000339000, 248), (1000421000, 249), (1000498000, 250), (1000499000, 251), (1000283000, 252), (1000481000, 253), (1000434000, 254), (1000416000, 255), (1000544000, 256), (1000528000, 257), (1000232000, 258), (1000235000, 259), (1000564000, 260)] },
    // 69: VkPhysicalDeviceProperties2
    Struct { size: 840, chain: true, full: &[f(16, Shape::One, Elem::Struct(4))], partial: &[f(16, Shape::One, Elem::Partial(4))], next: &[], next_partial: &[(1000392001, 343), (1000080000, 344), (1000196000, 345), (1000071004, 346), (1000053002, 347), (1000094000, 348), (1000117000, 349), (1000145002, 350), (1000130000, 351), (1000143003, 352), (1000148001, 353), (1000138001, 354), (1000168000, 355), (1000413001, 356), (1000470001, 357), (1000545001, 358), (1000562001, 359), (1000197000, 360), (1000101000, 361), (1000161002, 362), (1000207001, 363), (1000190000, 364), (1000525000, 365), (1000212000, 366), (1000199000, 367), (1000028001, 368), (1000511000, 369), (1000150014, 370), (1000347001, 371), (1000281001, 372), (1000225000, 373), (1000259002, 374), (50, 375), (52, 376), (54, 377), (56, 378), (1000287001, 379), (1000455001, 380), (1000286001, 381), (1000226002, 382), (1000495001, 383), (1000270001, 384), (1000254002, 385), (1000280001, 386), (1000322000, 387), (1000320001, 388), (1000451001, 389), (1000068002, 390)] },
    // 70: VkFormatProperties2
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Struct(2))], partial: &[f(16, Shape::One, Elem::Partial(2))], next: &[], next_partial: &[(1000158000, 391), (1000376001, 392), (1000360000, 393), (1000158006, 394)] },
    // 71: VkPhysicalDeviceImageFormatInfo2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000071000, 395), (1000147000, 281), (1000158002, 396), (1000246000, 284), (1000170000, 397)], next_partial: &[] },
    // 72: VkImageFormatProperties2
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Struct(3))], partial: &[f(16, Shape::One, Elem::Partial(3))], next: &[], next_partial: &[(1000071001, 398), (1000156005, 399), (1000170001, 400), (1000270009, 401)] },
    // 73: VkQueueFamilyProperties2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(5))], partial: &[f(16, Shape::One, Elem::Partial(5))], next: &[], next_partial: &[(1000388001, 402)] },
    // 74: VkPhysicalDeviceMemoryProperties2
    Struct { size: 536, chain: true, full: &[f(16, Shape::One, Elem::Struct(6))], partial: &[f(16, Shape::One, Elem::Partial(6))], next: &[], next_partial: &[(1000237000, 403)] },
    // 75: VkPhysicalDeviceSparseImageFormatInfo2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 76: VkSparseImageFormatProperties2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(15))], partial: &[f(16, Shape::One, Elem::Partial(15))], next: &[], next_partial: &[] },
    // 77: VkDeviceQueueInfo2
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000384005, 404)], next_partial: &[] },
    // 78: VkSamplerYcbcrConversionCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Struct(285)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 79: VkDescriptorUpdateTemplateCreateInfo
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(405)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Id), f(48, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Id), f(64, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 80: VkPhysicalDeviceExternalBufferInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000470006, 276)], next_partial: &[] },
    // 81: VkExternalBufferProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Struct(406))], partial: &[f(16, Shape::One, Elem::Partial(406))], next: &[], next_partial: &[] },
    // 82: VkPhysicalDeviceExternalFenceInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 83: VkExternalFenceProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 84: VkPhysicalDeviceExternalSemaphoreInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000207002, 275)], next_partial: &[] },
    // 85: VkExternalSemaphoreProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 86: VkDescriptorSetLayoutSupport
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[(1000161004, 407)] },
    // 87: VkRenderPassCreateInfo2
    Struct { size: 80, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(408)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(409)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(410)), f(64, Shape::One, Elem::Word(4)), f(72, Shape::Array(Count::Field(64, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 88: VkSubpassBeginInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 89: VkSubpassEndInfo
    Struct { size: 16, chain: true, full: &[], partial: &[], next: &[], next_partial: &[] },
    // 90: VkSemaphoreWaitInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Id), f(32, Shape::Array(Count::Field(20, 4)), Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 91: VkSemaphoreSignalInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 92: VkBufferDeviceAddressInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 93: VkDeviceMemoryOpaqueCaptureAddressInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 94: VkImageDrmFormatModifierPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 95: VkPhysicalDeviceToolProperties
    Struct { size: 1048, chain: true, full: &[f(16, Shape::Fixed(256), Elem::Word(1)), f(272, Shape::Fixed(256), Elem::Word(1)), f(528, Shape::One, Elem::Word(4)), f(532, Shape::Fixed(256), Elem::Word(1)), f(788, Shape::Fixed(256), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 96: VkPrivateDataSlotCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 97: VkDependencyInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(411)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(412)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(413))], partial: &[], next: &[], next_partial: &[] },
    // 98: VkSubmitInfo2
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(414)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(415)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(414))], partial: &[], next: &[], next_partial: &[] },
    // 99: VkCopyBufferInfo2
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(416))], partial: &[], next: &[], next_partial: &[] },
    // 100: VkCopyImageInfo2
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(44, 4)), Elem::Struct(417))], partial: &[], next: &[], next_partial: &[] },
    // 101: VkCopyBufferToImageInfo2
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(36, 4)), Elem::Struct(418))], partial: &[], next: &[], next_partial: &[] },
    // 102: VkCopyImageToBufferInfo2
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(418))], partial: &[], next: &[], next_partial: &[] },
    // 103: VkBlitImageInfo2
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(44, 4)), Elem::Struct(419)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 104: VkResolveImageInfo2
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(44, 4)), Elem::Struct(420))], partial: &[], next: &[], next_partial: &[] },
    // 105: VkRenderingInfo
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Struct(45)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(44, 4)), Elem::Struct(421)), f(56, Shape::Ptr, Elem::Struct(421)), f(64, Shape::Ptr, Elem::Struct(421))], partial: &[], next: &[(1000060003, 334), (1000376002, 422), (1000044006, 423)], next_partial: &[] },
    // 106: VkDeviceBufferMemoryRequirements
    Struct { size: 24, chain: true, full: &[f(16, Shape::Ptr, Elem::Struct(21))], partial: &[], next: &[], next_partial: &[] },
    // 107: VkDeviceImageMemoryRequirements
    Struct { size: 32, chain: true, full: &[f(16, Shape::Ptr, Elem::Struct(23)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 108: VkCalibratedTimestampInfoKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 109: VkConditionalRenderingBeginInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 110: VkMultiDrawInfoEXT
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 111: VkMultiDrawIndexedInfoEXT
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 112: VkVertexInputBindingDescription2EXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 113: VkVertexInputAttributeDescription2EXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 114: VkColorBlendEquationEXT
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 115: VkColorBlendAdvancedEXT
    Struct { size: 20, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 116: VkPhysicalDeviceFragmentShadingRateKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Struct(40))], partial: &[f(20, Shape::One, Elem::Partial(40))], next: &[], next_partial: &[] },
    // 117: VkRenderingAreaInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 118: VkDeviceImageSubresourceInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::Ptr, Elem::Struct(23)), f(24, Shape::Ptr, Elem::Struct(120))], partial: &[], next: &[], next_partial: &[] },
    // 119: VkSubresourceLayout2
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Struct(25))], partial: &[f(16, Shape::One, Elem::Partial(25))], next: &[], next_partial: &[(1000270008, 424)] },
    // 120: VkImageSubresource2
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Struct(24))], partial: &[], next: &[], next_partial: &[] },
    // 121: VkSampleLocationsInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Struct(40)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(28, 4)), Elem::Struct(425))], partial: &[], next: &[], next_partial: &[] },
    // 122: VkMultisamplePropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Struct(40))], partial: &[f(16, Shape::One, Elem::Partial(40))], next: &[], next_partial: &[] },
    // 123: VkMemoryUnmapInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 124: VkRenderingAttachmentLocationInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 125: VkRenderingInputAttachmentIndexInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(32, Shape::Ptr, Elem::Word(4)), f(40, Shape::Ptr, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 126: VkBindDescriptorSetsInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(36, 4)), Elem::Id), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Word(4))], partial: &[], next: &[(30, 31)], next_partial: &[] },
    // 127: VkPushConstantsInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(1))], partial: &[], next: &[(30, 31)], next_partial: &[] },
    // 128: VkPushDescriptorSetInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(36, 4)), Elem::Struct(36))], partial: &[], next: &[(30, 31)], next_partial: &[] },
    // 129: VkCopyImageToImageInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Id), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(52, 4)), Elem::Struct(417))], partial: &[], next: &[], next_partial: &[] },
    // 130: VkHostImageLayoutTransitionInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Struct(51))], partial: &[], next: &[], next_partial: &[] },
    // 131: VkAccelerationStructureCreateInfoKHR
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 132: VkAccelerationStructureBuildGeometryInfoKHR
    Struct { size: 80, chain: true, full: &[], partial: &[], next: &[], next_partial: &[] },
    // 133: VkCopyAccelerationStructureInfoKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 134: VkCopyAccelerationStructureToMemoryInfoKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Struct(426)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 135: VkCopyMemoryToAccelerationStructureInfoKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(427)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 136: VkAccelerationStructureDeviceAddressInfoKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 137: VkAccelerationStructureVersionInfoKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::Array(Count::Const(32)), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 138: VkAccelerationStructureBuildSizesInfoKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 139: VkStridedDeviceAddressRegionKHR
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 140: VkRayTracingPipelineCreateInfoKHR
    Struct { size: 104, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(290)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(428)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Ptr, Elem::Struct(301)), f(64, Shape::Ptr, Elem::Struct(429)), f(72, Shape::Ptr, Elem::Struct(299)), f(80, Shape::One, Elem::Id), f(88, Shape::One, Elem::Id), f(96, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000470005, 300), (1000192000, 302), (1000068000, 306)], next_partial: &[] },
    // 141: VkDepthBiasInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000283002, 430)], next_partial: &[] },
    // 142: VkDepthClampRangeEXT
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 143: VkApplicationInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::Text, Elem::Blank), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Text, Elem::Blank), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 144: VkExtent3D
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 145: VkPhysicalDeviceLimits
    Struct { size: 504, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(8)), f(56, Shape::One, Elem::Word(8)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4)), f(136, Shape::One, Elem::Word(4)), f(140, Shape::One, Elem::Word(4)), f(144, Shape::One, Elem::Word(4)), f(148, Shape::One, Elem::Word(4)), f(152, Shape::One, Elem::Word(4)), f(156, Shape::One, Elem::Word(4)), f(160, Shape::One, Elem::Word(4)), f(164, Shape::One, Elem::Word(4)), f(168, Shape::One, Elem::Word(4)), f(172, Shape::One, Elem::Word(4)), f(176, Shape::One, Elem::Word(4)), f(180, Shape::One, Elem::Word(4)), f(184, Shape::One, Elem::Word(4)), f(188, Shape::One, Elem::Word(4)), f(192, Shape::One, Elem::Word(4)), f(196, Shape::One, Elem::Word(4)), f(200, Shape::One, Elem::Word(4)), f(204, Shape::One, Elem::Word(4)), f(208, Shape::One, Elem::Word(4)), f(212, Shape::One, Elem::Word(4)), f(216, Shape::One, Elem::Word(4)), f(220, Shape::Fixed(3), Elem::Word(4)), f(232, Shape::One, Elem::Word(4)), f(236, Shape::Fixed(3), Elem::Word(4)), f(248, Shape::One, Elem::Word(4)), f(252, Shape::One, Elem::Word(4)), f(256, Shape::One, Elem::Word(4)), f(260, Shape::One, Elem::Word(4)), f(264, Shape::One, Elem::Word(4)), f(268, Shape::One, Elem::Word(4)), f(272, Shape::One, Elem::Word(4)), f(276, Shape::One, Elem::Word(4)), f(280, Shape::Fixed(2), Elem::Word(4)), f(288, Shape::Fixed(2), Elem::Word(4)), f(296, Shape::One, Elem::Word(4)), f(304, Shape::One, Elem::Word(8)), f(312, Shape::One, Elem::Word(8)), f(320, Shape::One, Elem::Word(8)), f(328, Shape::One, Elem::Word(8)), f(336, Shape::One, Elem::Word(4)), f(340, Shape::One, Elem::Word(4)), f(344, Shape::One, Elem::Word(4)), f(348, Shape::One, Elem::Word(4)), f(352, Shape::One, Elem::Word(4)), f(356, Shape::One, Elem::Word(4)), f(360, Shape::One, Elem::Word(4)), f(364, Shape::One, Elem::Word(4)), f(368, Shape::One, Elem::Word(4)), f(372, Shape::One, Elem::Word(4)), f(376, Shape::One, Elem::Word(4)), f(380, Shape::One, Elem::Word(4)), f(384, Shape::One, Elem::Word(4)), f(388, Shape::One, Elem::Word(4)), f(392, Shape::One, Elem::Word(4)), f(396, Shape::One, Elem::Word(4)), f(400, Shape::One, Elem::Word(4)), f(404, Shape::One, Elem::Word(4)), f(408, Shape::One, Elem::Word(4)), f(412, Shape::One, Elem::Word(4)), f(416, Shape::One, Elem::Word(4)), f(420, Shape::One, Elem::Word(4)), f(424, Shape::One, Elem::Word(4)), f(428, Shape::One, Elem::Word(4)), f(432, Shape::One, Elem::Word(4)), f(436, Shape::One, Elem::Word(4)), f(440, Shape::One, Elem::Word(4)), f(444, Shape::Fixed(2), Elem::Word(4)), f(452, Shape::Fixed(2), Elem::Word(4)), f(460, Shape::One, Elem::Word(4)), f(464, Shape::One, Elem::Word(4)), f(468, Shape::One, Elem::Word(4)), f(472, Shape::One, Elem::Word(4)), f(480, Shape::One, Elem::Word(8)), f(488, Shape::One, Elem::Word(8)), f(496, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 146: VkPhysicalDeviceSparseProperties
    Struct { size: 20, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 147: VkMemoryType
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 148: VkMemoryHeap
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 149: VkDeviceQueueCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Word(4))], partial: &[], next: &[(1000174000, 431)], next_partial: &[] },
    // 150: VkDevicePrivateDataCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 151: VkPhysicalDevicePrivateDataFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 152: VkPhysicalDeviceVariablePointersFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 153: VkPhysicalDeviceMultiviewFeatures
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 154: VkDeviceGroupDeviceCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Object)], partial: &[], next: &[], next_partial: &[] },
    // 155: VkPhysicalDevice16BitStorageFeatures
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 156: VkPhysicalDeviceShaderSubgroupExtendedTypesFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 157: VkPhysicalDeviceSamplerYcbcrConversionFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 158: VkPhysicalDeviceProtectedMemoryFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 159: VkPhysicalDeviceBlendOperationAdvancedFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 160: VkPhysicalDeviceMultiDrawFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 161: VkPhysicalDeviceInlineUniformBlockFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 162: VkPhysicalDeviceMaintenance4Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 163: VkPhysicalDeviceMaintenance5Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 164: VkPhysicalDeviceMaintenance6Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 165: VkPhysicalDeviceMaintenance7FeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 166: VkPhysicalDeviceShaderDrawParametersFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 167: VkPhysicalDeviceShaderFloat16Int8Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 168: VkPhysicalDeviceHostQueryResetFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 169: VkPhysicalDeviceGlobalPriorityQueryFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 170: VkPhysicalDeviceDescriptorIndexingFeatures
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 171: VkPhysicalDeviceTimelineSemaphoreFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 172: VkPhysicalDevice8BitStorageFeatures
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 173: VkPhysicalDeviceConditionalRenderingFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 174: VkPhysicalDeviceVulkanMemoryModelFeatures
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 175: VkPhysicalDeviceShaderAtomicInt64Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 176: VkPhysicalDeviceShaderAtomicFloatFeaturesEXT
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 177: VkPhysicalDeviceShaderAtomicFloat2FeaturesEXT
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 178: VkPhysicalDeviceVertexAttributeDivisorFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 179: VkPhysicalDeviceTransformFeedbackFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 180: VkPhysicalDeviceComputeShaderDerivativesFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 181: VkPhysicalDeviceFragmentShaderBarycentricFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 182: VkPhysicalDeviceAccelerationStructureFeaturesKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 183: VkPhysicalDeviceRayTracingPipelineFeaturesKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 184: VkPhysicalDeviceRayQueryFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 185: VkPhysicalDeviceRayTracingMaintenance1FeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 186: VkPhysicalDeviceScalarBlockLayoutFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 187: VkPhysicalDeviceUniformBufferStandardLayoutFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 188: VkPhysicalDeviceDepthClipEnableFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 189: VkPhysicalDeviceBufferDeviceAddressFeatures
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 190: VkPhysicalDeviceBufferDeviceAddressFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 191: VkPhysicalDeviceImagelessFramebufferFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 192: VkPhysicalDeviceTextureCompressionASTCHDRFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 193: VkPhysicalDeviceYcbcrImageArraysFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 194: VkPhysicalDeviceShaderClockFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 195: VkPhysicalDeviceIndexTypeUint8Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 196: VkPhysicalDeviceFragmentShaderInterlockFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 197: VkPhysicalDeviceSeparateDepthStencilLayoutsFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 198: VkPhysicalDevicePrimitiveTopologyListRestartFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 199: VkPhysicalDeviceShaderDemoteToHelperInvocationFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 200: VkPhysicalDeviceTexelBufferAlignmentFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 201: VkPhysicalDeviceSubgroupSizeControlFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 202: VkPhysicalDeviceLineRasterizationFeatures
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 203: VkPhysicalDevicePipelineCreationCacheControlFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 204: VkPhysicalDeviceVulkan11Features
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 205: VkPhysicalDeviceVulkan12Features
    Struct { size: 208, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4)), f(136, Shape::One, Elem::Word(4)), f(140, Shape::One, Elem::Word(4)), f(144, Shape::One, Elem::Word(4)), f(148, Shape::One, Elem::Word(4)), f(152, Shape::One, Elem::Word(4)), f(156, Shape::One, Elem::Word(4)), f(160, Shape::One, Elem::Word(4)), f(164, Shape::One, Elem::Word(4)), f(168, Shape::One, Elem::Word(4)), f(172, Shape::One, Elem::Word(4)), f(176, Shape::One, Elem::Word(4)), f(180, Shape::One, Elem::Word(4)), f(184, Shape::One, Elem::Word(4)), f(188, Shape::One, Elem::Word(4)), f(192, Shape::One, Elem::Word(4)), f(196, Shape::One, Elem::Word(4)), f(200, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 206: VkPhysicalDeviceVulkan13Features
    Struct { size: 80, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 207: VkPhysicalDeviceVulkan14Features
    Struct { size: 104, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 208: VkPhysicalDeviceCustomBorderColorFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 209: VkPhysicalDeviceBorderColorSwizzleFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 210: VkPhysicalDeviceExtendedDynamicStateFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 211: VkPhysicalDeviceExtendedDynamicState2FeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 212: VkPhysicalDeviceExtendedDynamicState3FeaturesEXT
    Struct { size: 144, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4)), f(136, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 213: VkPhysicalDeviceZeroInitializeWorkgroupMemoryFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 214: VkPhysicalDeviceShaderSubgroupUniformControlFlowFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 215: VkPhysicalDeviceRobustness2FeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 216: VkPhysicalDeviceImageRobustnessFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 217: VkPhysicalDeviceWorkgroupMemoryExplicitLayoutFeaturesKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 218: VkPhysicalDevice4444FormatsFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 219: VkPhysicalDeviceShaderImageAtomicInt64FeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 220: VkPhysicalDeviceFragmentShadingRateFeaturesKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 221: VkPhysicalDeviceShaderTerminateInvocationFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 222: VkPhysicalDeviceImage2DViewOf3DFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 223: VkPhysicalDeviceImageSlicedViewOf3DFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 224: VkPhysicalDeviceAttachmentFeedbackLoopDynamicStateFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 225: VkPhysicalDeviceLegacyVertexAttributesFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 226: VkPhysicalDeviceMutableDescriptorTypeFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 227: VkPhysicalDeviceDepthClipControlFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 228: VkPhysicalDeviceDepthClampControlFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 229: VkPhysicalDeviceVertexInputDynamicStateFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 230: VkPhysicalDeviceShaderRelaxedExtendedInstructionFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 231: VkPhysicalDeviceColorWriteEnableFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 232: VkPhysicalDeviceSynchronization2Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 233: VkPhysicalDeviceHostImageCopyFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 234: VkPhysicalDevicePrimitivesGeneratedQueryFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 235: VkPhysicalDeviceLegacyDitheringFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 236: VkPhysicalDeviceMultisampledRenderToSingleSampledFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 237: VkPhysicalDevicePipelineProtectedAccessFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 238: VkPhysicalDeviceYcbcr2Plane444FormatsFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 239: VkPhysicalDeviceProvokingVertexFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 240: VkPhysicalDeviceShaderIntegerDotProductFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 241: VkPhysicalDeviceDynamicRenderingFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 242: VkPhysicalDeviceImageViewMinLodFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 243: VkPhysicalDeviceRasterizationOrderAttachmentAccessFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 244: VkPhysicalDeviceGraphicsPipelineLibraryFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 245: VkPhysicalDeviceNestedCommandBufferFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 246: VkPhysicalDeviceNonSeamlessCubeMapFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 247: VkPhysicalDevicePipelineRobustnessFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 248: VkPhysicalDeviceAttachmentFeedbackLoopLayoutFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 249: VkPhysicalDeviceDepthClampZeroOneFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 250: VkPhysicalDevicePipelineLibraryGroupHandlesFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 251: VkPhysicalDeviceDynamicRenderingUnusedAttachmentsFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 252: VkPhysicalDeviceDepthBiasControlFeaturesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 253: VkPhysicalDeviceRayTracingPositionFetchFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 254: VkPhysicalDeviceShaderMaximalReconvergenceFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 255: VkPhysicalDeviceShaderSubgroupRotateFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 256: VkPhysicalDeviceShaderExpectAssumeFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 257: VkPhysicalDeviceShaderFloatControls2Features
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 258: VkPhysicalDeviceDynamicRenderingLocalReadFeatures
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 259: VkPhysicalDeviceShaderQuadControlFeaturesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 260: VkPhysicalDeviceShaderReplicatedCompositesFeaturesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 261: VkDeviceGroupSubmitInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 262: VkProtectedSubmitInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 263: VkTimelineSemaphoreSubmitInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(8)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 264: VkExportMemoryAllocateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 265: VkMemoryAllocateFlagsInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 266: VkMemoryDedicatedAllocateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 267: VkMemoryOpaqueCaptureAddressAllocateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 268: VkImportMemoryResourceInfoMESA
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 269: VkSparseBufferMemoryBindInfo
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Id), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(432))], partial: &[], next: &[], next_partial: &[] },
    // 270: VkSparseImageOpaqueMemoryBindInfo
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Id), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(432))], partial: &[], next: &[], next_partial: &[] },
    // 271: VkSparseImageMemoryBindInfo
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Id), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(433))], partial: &[], next: &[], next_partial: &[] },
    // 272: VkDeviceGroupBindSparseInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 273: VkExportFenceCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 274: VkExportSemaphoreCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 275: VkSemaphoreTypeCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 276: VkBufferUsageFlags2CreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 277: VkExternalMemoryBufferCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 278: VkBufferOpaqueCaptureAddressCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 279: VkBufferDeviceAddressCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 280: VkExternalMemoryImageCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 281: VkImageFormatListCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 282: VkImageDrmFormatModifierListCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 283: VkImageDrmFormatModifierExplicitCreateInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(25))], partial: &[], next: &[], next_partial: &[] },
    // 284: VkImageStencilUsageCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 285: VkComponentMapping
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 286: VkImageViewUsageCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 287: VkImageViewSlicedCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 288: VkSamplerYcbcrConversionInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 289: VkImageViewMinLodCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 290: VkPipelineShaderStageCreateInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::Text, Elem::Blank), f(40, Shape::Ptr, Elem::Struct(434))], partial: &[], next: &[(16, 27), (1000225001, 435), (1000068000, 306)], next_partial: &[] },
    // 291: VkPipelineVertexInputStateCreateInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(436)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(437))], partial: &[], next: &[(1000190001, 438)], next_partial: &[] },
    // 292: VkPipelineInputAssemblyStateCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 293: VkPipelineTessellationStateCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000117003, 439)], next_partial: &[] },
    // 294: VkPipelineViewportStateCreateInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(44)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(45))], partial: &[], next: &[(1000355001, 440), (1000582001, 441)], next_partial: &[] },
    // 295: VkPipelineRasterizationStateCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000101001, 442), (1000028002, 443), (1000102001, 444), (1000259001, 445), (1000254001, 446), (1000283002, 430)], next_partial: &[] },
    // 296: VkPipelineMultisampleStateCreateInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Mask(20)), Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000143002, 447)], next_partial: &[] },
    // 297: VkPipelineDepthStencilStateCreateInfo
    Struct { size: 104, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Struct(448)), f(68, Shape::One, Elem::Struct(448)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 298: VkPipelineColorBlendStateCreateInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(28, 4)), Elem::Struct(449)), f(40, Shape::Fixed(4), Elem::Word(4))], partial: &[], next: &[(1000148002, 450), (1000381001, 451)], next_partial: &[] },
    // 299: VkPipelineDynamicStateCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 300: VkPipelineCreateFlags2CreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 301: VkPipelineLibraryCreateInfoKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 302: VkPipelineCreationFeedbackCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::Ptr, Elem::Struct(452)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(452))], partial: &[], next: &[], next_partial: &[] },
    // 303: VkPipelineFragmentShadingRateStateCreateInfoKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Struct(40)), f(24, Shape::Fixed(2), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 304: VkPipelineRenderingCreateInfo
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 305: VkGraphicsPipelineLibraryCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 306: VkPipelineRobustnessCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 307: VkPushConstantRange
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 308: VkSamplerReductionModeCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 309: VkSamplerCustomBorderColorCreateInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(50)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 310: VkSamplerBorderColorComponentMappingCreateInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Struct(285)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 311: VkDescriptorSetLayoutBinding
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id).when(When::OneOf(4, 1 << 0 | 1 << 1))], partial: &[], next: &[], next_partial: &[] },
    // 312: VkDescriptorSetLayoutBindingFlagsCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 313: VkMutableDescriptorTypeCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(453))], partial: &[], next: &[], next_partial: &[] },
    // 314: VkDescriptorPoolSize
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 315: VkDescriptorPoolInlineUniformBlockCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 316: VkDescriptorSetVariableDescriptorCountAllocateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 317: VkDescriptorImageInfo
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Id).when(When::Known), f(8, Shape::One, Elem::Id).when(When::Known), f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 318: VkDescriptorBufferInfo
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Id), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 319: VkWriteDescriptorSetInlineUniformBlock
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 320: VkWriteDescriptorSetAccelerationStructureKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 321: VkFramebufferAttachmentsCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(454))], partial: &[], next: &[], next_partial: &[] },
    // 322: VkAttachmentDescription
    Struct { size: 36, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 323: VkSubpassDescription
    Struct { size: 72, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(455)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(455)), f(40, Shape::Array(Count::Field(24, 4)), Elem::Struct(455)), f(48, Shape::Ptr, Elem::Struct(455)), f(56, Shape::One, Elem::Word(4)), f(64, Shape::Array(Count::Field(56, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 324: VkSubpassDependency
    Struct { size: 28, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 325: VkRenderPassMultiviewCreateInfo
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 326: VkRenderPassInputAttachmentAspectCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(456))], partial: &[], next: &[], next_partial: &[] },
    // 327: VkCommandBufferInheritanceInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000081000, 457), (1000044004, 458), (1000232001, 124), (1000232002, 125)], next_partial: &[] },
    // 328: VkDeviceGroupCommandBufferBeginInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 329: VkOffset2D
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 330: VkImageSubresourceLayers
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 331: VkOffset3D
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 332: VkClearValue
    Struct { size: 16, chain: false, full: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Struct(50))], partial: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Struct(50))], next: &[], next_partial: &[] },
    // 333: VkExternalMemoryAcquireUnmodifiedEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 334: VkDeviceGroupRenderPassBeginInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(20, 4)), Elem::Struct(45))], partial: &[], next: &[], next_partial: &[] },
    // 335: VkRenderPassSampleLocationsBeginInfoEXT
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(459)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(460))], partial: &[], next: &[], next_partial: &[] },
    // 336: VkRenderPassAttachmentBeginInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id)], partial: &[], next: &[], next_partial: &[] },
    // 337: VkBindBufferMemoryDeviceGroupInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 338: VkBindMemoryStatus
    Struct { size: 24, chain: true, full: &[f(16, Shape::Ptr, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 339: VkBindImageMemoryDeviceGroupInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(45))], partial: &[], next: &[], next_partial: &[] },
    // 340: VkBindImagePlaneMemoryInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 341: VkImagePlaneMemoryRequirementsInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 342: VkMemoryDedicatedRequirements
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 343: VkPhysicalDeviceMultiDrawPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 344: VkPhysicalDevicePushDescriptorProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 345: VkPhysicalDeviceDriverProperties
    Struct { size: 536, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::Fixed(256), Elem::Word(1)), f(276, Shape::Fixed(256), Elem::Word(1)), f(532, Shape::One, Elem::Struct(461))], partial: &[f(532, Shape::One, Elem::Partial(461))], next: &[], next_partial: &[] },
    // 346: VkPhysicalDeviceIDProperties
    Struct { size: 64, chain: true, full: &[f(16, Shape::Fixed(16), Elem::Word(1)), f(32, Shape::Fixed(16), Elem::Word(1)), f(48, Shape::Fixed(8), Elem::Word(1)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 347: VkPhysicalDeviceMultiviewProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 348: VkPhysicalDeviceSubgroupProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 349: VkPhysicalDevicePointClippingProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 350: VkPhysicalDeviceProtectedMemoryProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 351: VkPhysicalDeviceSamplerFilterMinmaxProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 352: VkPhysicalDeviceSampleLocationsPropertiesEXT
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Struct(40)), f(28, Shape::Fixed(2), Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4))], partial: &[f(20, Shape::One, Elem::Partial(40))], next: &[], next_partial: &[] },
    // 353: VkPhysicalDeviceBlendOperationAdvancedPropertiesEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 354: VkPhysicalDeviceInlineUniformBlockProperties
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 355: VkPhysicalDeviceMaintenance3Properties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 356: VkPhysicalDeviceMaintenance4Properties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 357: VkPhysicalDeviceMaintenance5Properties
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 358: VkPhysicalDeviceMaintenance6Properties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 359: VkPhysicalDeviceMaintenance7PropertiesKHR
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 360: VkPhysicalDeviceFloatControlsProperties
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 361: VkPhysicalDeviceConservativeRasterizationPropertiesEXT
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 362: VkPhysicalDeviceDescriptorIndexingProperties
    Struct { size: 112, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 363: VkPhysicalDeviceTimelineSemaphoreProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 364: VkPhysicalDeviceVertexAttributeDivisorPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 365: VkPhysicalDeviceVertexAttributeDivisorProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 366: VkPhysicalDevicePCIBusInfoPropertiesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 367: VkPhysicalDeviceDepthStencilResolveProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 368: VkPhysicalDeviceTransformFeedbackPropertiesEXT
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 369: VkPhysicalDeviceComputeShaderDerivativesPropertiesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 370: VkPhysicalDeviceAccelerationStructurePropertiesKHR
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 371: VkPhysicalDeviceRayTracingPipelinePropertiesKHR
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 372: VkPhysicalDeviceTexelBufferAlignmentProperties
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 373: VkPhysicalDeviceSubgroupSizeControlProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 374: VkPhysicalDeviceLineRasterizationProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 375: VkPhysicalDeviceVulkan11Properties
    Struct { size: 112, chain: true, full: &[f(16, Shape::Fixed(16), Elem::Word(1)), f(32, Shape::Fixed(16), Elem::Word(1)), f(48, Shape::Fixed(8), Elem::Word(1)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 376: VkPhysicalDeviceVulkan12Properties
    Struct { size: 736, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::Fixed(256), Elem::Word(1)), f(276, Shape::Fixed(256), Elem::Word(1)), f(532, Shape::One, Elem::Struct(461)), f(536, Shape::One, Elem::Word(4)), f(540, Shape::One, Elem::Word(4)), f(544, Shape::One, Elem::Word(4)), f(548, Shape::One, Elem::Word(4)), f(552, Shape::One, Elem::Word(4)), f(556, Shape::One, Elem::Word(4)), f(560, Shape::One, Elem::Word(4)), f(564, Shape::One, Elem::Word(4)), f(568, Shape::One, Elem::Word(4)), f(572, Shape::One, Elem::Word(4)), f(576, Shape::One, Elem::Word(4)), f(580, Shape::One, Elem::Word(4)), f(584, Shape::One, Elem::Word(4)), f(588, Shape::One, Elem::Word(4)), f(592, Shape::One, Elem::Word(4)), f(596, Shape::One, Elem::Word(4)), f(600, Shape::One, Elem::Word(4)), f(604, Shape::One, Elem::Word(4)), f(608, Shape::One, Elem::Word(4)), f(612, Shape::One, Elem::Word(4)), f(616, Shape::One, Elem::Word(4)), f(620, Shape::One, Elem::Word(4)), f(624, Shape::One, Elem::Word(4)), f(628, Shape::One, Elem::Word(4)), f(632, Shape::One, Elem::Word(4)), f(636, Shape::One, Elem::Word(4)), f(640, Shape::One, Elem::Word(4)), f(644, Shape::One, Elem::Word(4)), f(648, Shape::One, Elem::Word(4)), f(652, Shape::One, Elem::Word(4)), f(656, Shape::One, Elem::Word(4)), f(660, Shape::One, Elem::Word(4)), f(664, Shape::One, Elem::Word(4)), f(668, Shape::One, Elem::Word(4)), f(672, Shape::One, Elem::Word(4)), f(676, Shape::One, Elem::Word(4)), f(680, Shape::One, Elem::Word(4)), f(684, Shape::One, Elem::Word(4)), f(688, Shape::One, Elem::Word(4)), f(692, Shape::One, Elem::Word(4)), f(696, Shape::One, Elem::Word(4)), f(700, Shape::One, Elem::Word(4)), f(704, Shape::One, Elem::Word(4)), f(708, Shape::One, Elem::Word(4)), f(712, Shape::One, Elem::Word(4)), f(716, Shape::One, Elem::Word(4)), f(720, Shape::One, Elem::Word(8)), f(728, Shape::One, Elem::Word(4))], partial: &[f(532, Shape::One, Elem::Partial(461))], next: &[], next_partial: &[] },
    // 377: VkPhysicalDeviceVulkan13Properties
    Struct { size: 216, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4)), f(136, Shape::One, Elem::Word(4)), f(140, Shape::One, Elem::Word(4)), f(144, Shape::One, Elem::Word(4)), f(148, Shape::One, Elem::Word(4)), f(152, Shape::One, Elem::Word(4)), f(156, Shape::One, Elem::Word(4)), f(160, Shape::One, Elem::Word(4)), f(164, Shape::One, Elem::Word(4)), f(168, Shape::One, Elem::Word(4)), f(172, Shape::One, Elem::Word(4)), f(176, Shape::One, Elem::Word(8)), f(184, Shape::One, Elem::Word(4)), f(192, Shape::One, Elem::Word(8)), f(200, Shape::One, Elem::Word(4)), f(208, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 378: VkPhysicalDeviceVulkan14Properties
    Struct { size: 144, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::Array(Count::Field(92, 4)), Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(112, Shape::Array(Count::Field(104, 4)), Elem::Word(4)), f(120, Shape::Fixed(16), Elem::Word(1)), f(136, Shape::One, Elem::Word(4))], partial: &[f(92, Shape::One, Elem::Word(4)), f(96, Shape::Array(Count::Field(92, 4)), Elem::Blank), f(104, Shape::One, Elem::Word(4)), f(112, Shape::Array(Count::Field(104, 4)), Elem::Blank)], next: &[], next_partial: &[] },
    // 379: VkPhysicalDeviceCustomBorderColorPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 380: VkPhysicalDeviceExtendedDynamicState3PropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 381: VkPhysicalDeviceRobustness2PropertiesEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 382: VkPhysicalDeviceFragmentShadingRatePropertiesKHR
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Struct(40)), f(24, Shape::One, Elem::Struct(40)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Struct(40)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4))], partial: &[f(16, Shape::One, Elem::Partial(40)), f(24, Shape::One, Elem::Partial(40)), f(48, Shape::One, Elem::Partial(40))], next: &[], next_partial: &[] },
    // 383: VkPhysicalDeviceLegacyVertexAttributesPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 384: VkPhysicalDeviceHostImageCopyProperties
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(4)), f(48, Shape::Fixed(16), Elem::Word(1)), f(64, Shape::One, Elem::Word(4))], partial: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Blank), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Blank)], next: &[], next_partial: &[] },
    // 385: VkPhysicalDeviceProvokingVertexPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 386: VkPhysicalDeviceShaderIntegerDotProductProperties
    Struct { size: 136, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Word(4)), f(68, Shape::One, Elem::Word(4)), f(72, Shape::One, Elem::Word(4)), f(76, Shape::One, Elem::Word(4)), f(80, Shape::One, Elem::Word(4)), f(84, Shape::One, Elem::Word(4)), f(88, Shape::One, Elem::Word(4)), f(92, Shape::One, Elem::Word(4)), f(96, Shape::One, Elem::Word(4)), f(100, Shape::One, Elem::Word(4)), f(104, Shape::One, Elem::Word(4)), f(108, Shape::One, Elem::Word(4)), f(112, Shape::One, Elem::Word(4)), f(116, Shape::One, Elem::Word(4)), f(120, Shape::One, Elem::Word(4)), f(124, Shape::One, Elem::Word(4)), f(128, Shape::One, Elem::Word(4)), f(132, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 387: VkPhysicalDeviceFragmentShaderBarycentricPropertiesKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 388: VkPhysicalDeviceGraphicsPipelineLibraryPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 389: VkPhysicalDeviceNestedCommandBufferPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 390: VkPhysicalDevicePipelineRobustnessProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 391: VkDrmFormatModifierPropertiesListEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(462))], partial: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Partial(462))], next: &[], next_partial: &[] },
    // 392: VkSubpassResolvePerformanceQueryEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 393: VkFormatProperties3
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 394: VkDrmFormatModifierPropertiesList2EXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(463))], partial: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Partial(463))], next: &[], next_partial: &[] },
    // 395: VkPhysicalDeviceExternalImageFormatInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 396: VkPhysicalDeviceImageDrmFormatModifierInfoEXT
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(28, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 397: VkPhysicalDeviceImageViewImageFormatInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 398: VkExternalImageFormatProperties
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Struct(406))], partial: &[f(16, Shape::One, Elem::Partial(406))], next: &[], next_partial: &[] },
    // 399: VkSamplerYcbcrConversionImageFormatProperties
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 400: VkFilterCubicImageViewImageFormatPropertiesEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 401: VkHostImageCopyDevicePerformanceQuery
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 402: VkQueueFamilyGlobalPriorityProperties
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::Fixed(16), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 403: VkPhysicalDeviceMemoryBudgetPropertiesEXT
    Struct { size: 272, chain: true, full: &[f(16, Shape::Fixed(16), Elem::Word(8)), f(144, Shape::Fixed(16), Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 404: VkDeviceQueueTimelineInfoMESA
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 405: VkDescriptorUpdateTemplateEntry
    Struct { size: 32, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 406: VkExternalMemoryProperties
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 407: VkDescriptorSetVariableDescriptorCountLayoutSupport
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 408: VkAttachmentDescription2
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000241002, 464)], next_partial: &[] },
    // 409: VkSubpassDescription2
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(28, 4)), Elem::Struct(465)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(465)), f(56, Shape::Array(Count::Field(40, 4)), Elem::Struct(465)), f(64, Shape::Ptr, Elem::Struct(465)), f(72, Shape::One, Elem::Word(4)), f(80, Shape::Array(Count::Field(72, 4)), Elem::Word(4))], partial: &[], next: &[(1000199001, 466), (1000226000, 467), (1000376002, 422)], next_partial: &[] },
    // 410: VkSubpassDependency2
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000314000, 411)], next_partial: &[] },
    // 411: VkMemoryBarrier2
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 412: VkBufferMemoryBarrier2
    Struct { size: 80, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Id), f(64, Shape::One, Elem::Word(8)), f(72, Shape::One, Elem::Word(8))], partial: &[], next: &[(1000453000, 333)], next_partial: &[] },
    // 413: VkImageMemoryBarrier2
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4)), f(60, Shape::One, Elem::Word(4)), f(64, Shape::One, Elem::Id), f(72, Shape::One, Elem::Struct(51))], partial: &[], next: &[(1000143000, 121), (1000453000, 333)], next_partial: &[] },
    // 414: VkSemaphoreSubmitInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 415: VkCommandBufferSubmitInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Object), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 416: VkBufferCopy2
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 417: VkImageCopy2
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Struct(330)), f(32, Shape::One, Elem::Struct(331)), f(44, Shape::One, Elem::Struct(330)), f(60, Shape::One, Elem::Struct(331)), f(72, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 418: VkBufferImageCopy2
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Struct(330)), f(48, Shape::One, Elem::Struct(331)), f(60, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 419: VkImageBlit2
    Struct { size: 96, chain: true, full: &[f(16, Shape::One, Elem::Struct(330)), f(32, Shape::Fixed(2), Elem::Struct(331)), f(56, Shape::One, Elem::Struct(330)), f(72, Shape::Fixed(2), Elem::Struct(331))], partial: &[], next: &[], next_partial: &[] },
    // 420: VkImageResolve2
    Struct { size: 88, chain: true, full: &[f(16, Shape::One, Elem::Struct(330)), f(32, Shape::One, Elem::Struct(331)), f(44, Shape::One, Elem::Struct(330)), f(60, Shape::One, Elem::Struct(331)), f(72, Shape::One, Elem::Struct(144))], partial: &[], next: &[], next_partial: &[] },
    // 421: VkRenderingAttachmentInfo
    Struct { size: 72, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id).when(When::IsNot(28, 0)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(52, Shape::One, Elem::Struct(332))], partial: &[], next: &[], next_partial: &[] },
    // 422: VkMultisampledRenderToSingleSampledInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 423: VkRenderingFragmentShadingRateAttachmentInfoKHR
    Struct { size: 40, chain: true, full: &[f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Struct(40))], partial: &[], next: &[], next_partial: &[] },
    // 424: VkSubresourceHostMemcpySize
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 425: VkSampleLocationEXT
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 426: VkDeviceOrHostAddressKHR
    Struct { size: 8, chain: false, full: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))], partial: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))], next: &[], next_partial: &[] },
    // 427: VkDeviceOrHostAddressConstKHR
    Struct { size: 8, chain: false, full: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))], partial: &[f(0, Shape::Const(0), Elem::Blank), f(0, Shape::One, Elem::Word(8))], next: &[], next_partial: &[] },
    // 428: VkRayTracingShaderGroupCreateInfoKHR
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Null, Elem::Blank)], partial: &[], next: &[], next_partial: &[] },
    // 429: VkRayTracingPipelineInterfaceCreateInfoKHR
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 430: VkDepthBiasRepresentationInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 431: VkDeviceQueueGlobalPriorityCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 432: VkSparseMemoryBind
    Struct { size: 40, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 433: VkSparseImageMemoryBind
    Struct { size: 64, chain: false, full: &[f(0, Shape::One, Elem::Struct(24)), f(12, Shape::One, Elem::Struct(331)), f(24, Shape::One, Elem::Struct(144)), f(40, Shape::One, Elem::Id), f(48, Shape::One, Elem::Word(8)), f(56, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 434: VkSpecializationInfo
    Struct { size: 32, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(8, Shape::Array(Count::Field(0, 4)), Elem::Struct(468)), f(16, Shape::One, Elem::Word(8)), f(24, Shape::Array(Count::Field(16, 8)), Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 435: VkPipelineShaderStageRequiredSubgroupSizeCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 436: VkVertexInputBindingDescription
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 437: VkVertexInputAttributeDescription
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 438: VkPipelineVertexInputDivisorStateCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(469))], partial: &[], next: &[], next_partial: &[] },
    // 439: VkPipelineTessellationDomainOriginStateCreateInfo
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 440: VkPipelineViewportDepthClipControlCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 441: VkPipelineViewportDepthClampControlCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(142))], partial: &[], next: &[], next_partial: &[] },
    // 442: VkPipelineRasterizationConservativeStateCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 443: VkPipelineRasterizationStateStreamCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 444: VkPipelineRasterizationDepthClipStateCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 445: VkPipelineRasterizationLineStateCreateInfo
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(2))], partial: &[], next: &[], next_partial: &[] },
    // 446: VkPipelineRasterizationProvokingVertexStateCreateInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 447: VkPipelineSampleLocationsStateCreateInfoEXT
    Struct { size: 64, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Struct(121))], partial: &[], next: &[], next_partial: &[] },
    // 448: VkStencilOpState
    Struct { size: 28, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 449: VkPipelineColorBlendAttachmentState
    Struct { size: 32, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 450: VkPipelineColorBlendAdvancedStateCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 451: VkPipelineColorWriteCreateInfoEXT
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 452: VkPipelineCreationFeedback
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 453: VkMutableDescriptorTypeListEXT
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(8, Shape::Array(Count::Field(0, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 454: VkFramebufferAttachmentImageInfo
    Struct { size: 48, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(28, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(36, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(36, 4)), Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 455: VkAttachmentReference
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 456: VkInputAttachmentAspectReference
    Struct { size: 12, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 457: VkCommandBufferInheritanceConditionalRenderingInfoEXT
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 458: VkCommandBufferInheritanceRenderingInfo
    Struct { size: 56, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(44, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 459: VkAttachmentSampleLocationsEXT
    Struct { size: 48, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Struct(121))], partial: &[], next: &[], next_partial: &[] },
    // 460: VkSubpassSampleLocationsEXT
    Struct { size: 48, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Struct(121))], partial: &[], next: &[], next_partial: &[] },
    // 461: VkConformanceVersion
    Struct { size: 4, chain: false, full: &[f(0, Shape::One, Elem::Word(1)), f(1, Shape::One, Elem::Word(1)), f(2, Shape::One, Elem::Word(1)), f(3, Shape::One, Elem::Word(1))], partial: &[], next: &[], next_partial: &[] },
    // 462: VkDrmFormatModifierPropertiesEXT
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(4)), f(12, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 463: VkDrmFormatModifierProperties2EXT
    Struct { size: 24, chain: false, full: &[f(0, Shape::One, Elem::Word(8)), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 464: VkAttachmentDescriptionStencilLayout
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 465: VkAttachmentReference2
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], partial: &[], next: &[(1000241001, 470)], next_partial: &[] },
    // 466: VkSubpassDescriptionDepthStencilResolve
    Struct { size: 32, chain: true, full: &[f(16, Shape::One, Elem::Word(4)), f(20, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(465))], partial: &[], next: &[], next_partial: &[] },
    // 467: VkFragmentShadingRateAttachmentInfoKHR
    Struct { size: 32, chain: true, full: &[f(16, Shape::Ptr, Elem::Struct(465)), f(24, Shape::One, Elem::Struct(40))], partial: &[], next: &[], next_partial: &[] },
    // 468: VkSpecializationMapEntry
    Struct { size: 16, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4)), f(8, Shape::One, Elem::Word(8))], partial: &[], next: &[], next_partial: &[] },
    // 469: VkVertexInputBindingDivisorDescription
    Struct { size: 8, chain: false, full: &[f(0, Shape::One, Elem::Word(4)), f(4, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
    // 470: VkAttachmentReferenceStencilLayout
    Struct { size: 24, chain: true, full: &[f(16, Shape::One, Elem::Word(4))], partial: &[], next: &[], next_partial: &[] },
];

pub static CREATE_INSTANCE: Command = Command { op: 0, returns: 4, request: &[f(0, Shape::Ptr, Elem::Struct(0)), f(8, Shape::Null, Elem::Blank), f(16, Shape::Ptr, Elem::Object)], reply: &[f(16, Shape::Ptr, Elem::New)] };
pub static DESTROY_INSTANCE: Command = Command { op: 1, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Null, Elem::Blank)], reply: &[] };
pub static ENUMERATE_PHYSICAL_DEVICES: Command = Command { op: 2, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Object)], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::New)] };
pub static GET_PHYSICAL_DEVICE_FEATURES: Command = Command { op: 3, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(1))], reply: &[f(8, Shape::Ptr, Elem::Struct(1))] };
pub static GET_PHYSICAL_DEVICE_FORMAT_PROPERTIES: Command = Command { op: 4, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Ptr, Elem::Partial(2))], reply: &[f(16, Shape::Ptr, Elem::Struct(2))] };
pub static GET_PHYSICAL_DEVICE_IMAGE_FORMAT_PROPERTIES: Command = Command { op: 5, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Ptr, Elem::Partial(3))], reply: &[f(48, Shape::Ptr, Elem::Struct(3))] };
pub static GET_PHYSICAL_DEVICE_PROPERTIES: Command = Command { op: 6, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(4))], reply: &[f(8, Shape::Ptr, Elem::Struct(4))] };
pub static GET_PHYSICAL_DEVICE_QUEUE_FAMILY_PROPERTIES: Command = Command { op: 7, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(5))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(5))] };
pub static GET_PHYSICAL_DEVICE_MEMORY_PROPERTIES: Command = Command { op: 8, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(6))], reply: &[f(8, Shape::Ptr, Elem::Struct(6))] };
pub static CREATE_DEVICE: Command = Command { op: 11, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(7)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::Object)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_DEVICE: Command = Command { op: 12, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Null, Elem::Blank)], reply: &[] };
pub static ENUMERATE_INSTANCE_EXTENSION_PROPERTIES: Command = Command { op: 13, returns: 4, request: &[f(0, Shape::Text, Elem::Blank), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(8))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(8))] };
pub static ENUMERATE_DEVICE_EXTENSION_PROPERTIES: Command = Command { op: 14, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Text, Elem::Blank), f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Partial(8))], reply: &[f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Struct(8))] };
pub static ENUMERATE_INSTANCE_LAYER_PROPERTIES: Command = Command { op: 15, returns: 4, request: &[f(0, Shape::Ptr, Elem::Word(4)), f(8, Shape::Array(Count::Behind(0, 4)), Elem::Partial(9))], reply: &[f(0, Shape::Ptr, Elem::Word(4)), f(8, Shape::Array(Count::Behind(0, 4)), Elem::Struct(9))] };
pub static ENUMERATE_DEVICE_LAYER_PROPERTIES: Command = Command { op: 16, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(9))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(9))] };
pub static GET_DEVICE_QUEUE: Command = Command { op: 17, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Object)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static QUEUE_SUBMIT: Command = Command { op: 18, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(10)), f(24, Shape::One, Elem::Id)], reply: &[] };
pub static QUEUE_WAIT_IDLE: Command = Command { op: 19, returns: 4, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static DEVICE_WAIT_IDLE: Command = Command { op: 20, returns: 4, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static ALLOCATE_MEMORY: Command = Command { op: 21, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(11)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static FREE_MEMORY: Command = Command { op: 22, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static UNMAP_MEMORY: Command = Command { op: 24, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static FLUSH_MAPPED_MEMORY_RANGES: Command = Command { op: 25, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(12))], reply: &[] };
pub static INVALIDATE_MAPPED_MEMORY_RANGES: Command = Command { op: 26, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(12))], reply: &[] };
pub static GET_DEVICE_MEMORY_COMMITMENT: Command = Command { op: 27, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Blank)], reply: &[f(16, Shape::Ptr, Elem::Word(8))] };
pub static BIND_BUFFER_MEMORY: Command = Command { op: 28, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8))], reply: &[] };
pub static BIND_IMAGE_MEMORY: Command = Command { op: 29, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(8))], reply: &[] };
pub static GET_BUFFER_MEMORY_REQUIREMENTS: Command = Command { op: 30, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Partial(13))], reply: &[f(16, Shape::Ptr, Elem::Struct(13))] };
pub static GET_IMAGE_MEMORY_REQUIREMENTS: Command = Command { op: 31, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Partial(13))], reply: &[f(16, Shape::Ptr, Elem::Struct(13))] };
pub static GET_IMAGE_SPARSE_MEMORY_REQUIREMENTS: Command = Command { op: 32, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Partial(14))], reply: &[f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Struct(14))] };
pub static GET_PHYSICAL_DEVICE_SPARSE_IMAGE_FORMAT_PROPERTIES: Command = Command { op: 33, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Ptr, Elem::Word(4)), f(56, Shape::Array(Count::Behind(48, 4)), Elem::Partial(15))], reply: &[f(48, Shape::Ptr, Elem::Word(4)), f(56, Shape::Array(Count::Behind(48, 4)), Elem::Struct(15))] };
pub static QUEUE_BIND_SPARSE: Command = Command { op: 34, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(16)), f(24, Shape::One, Elem::Id)], reply: &[] };
pub static CREATE_FENCE: Command = Command { op: 35, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(17)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_FENCE: Command = Command { op: 36, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static RESET_FENCES: Command = Command { op: 37, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id)], reply: &[] };
pub static GET_FENCE_STATUS: Command = Command { op: 38, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static WAIT_FOR_FENCES: Command = Command { op: 39, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8))], reply: &[] };
pub static CREATE_SEMAPHORE: Command = Command { op: 40, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(18)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_SEMAPHORE: Command = Command { op: 41, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_EVENT: Command = Command { op: 42, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(19)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_EVENT: Command = Command { op: 43, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_EVENT_STATUS: Command = Command { op: 44, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static SET_EVENT: Command = Command { op: 45, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static RESET_EVENT: Command = Command { op: 46, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static CREATE_QUERY_POOL: Command = Command { op: 47, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(20)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_QUERY_POOL: Command = Command { op: 48, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_QUERY_POOL_RESULTS: Command = Command { op: 49, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::Array(Count::Field(32, 8)), Elem::Blank), f(48, Shape::One, Elem::Word(8)), f(56, Shape::One, Elem::Word(4))], reply: &[f(40, Shape::Array(Count::Field(32, 8)), Elem::Word(1))] };
pub static CREATE_BUFFER: Command = Command { op: 50, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(21)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_BUFFER: Command = Command { op: 51, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_BUFFER_VIEW: Command = Command { op: 52, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(22)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_BUFFER_VIEW: Command = Command { op: 53, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_IMAGE: Command = Command { op: 54, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(23)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_IMAGE: Command = Command { op: 55, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_IMAGE_SUBRESOURCE_LAYOUT: Command = Command { op: 56, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Struct(24)), f(24, Shape::Ptr, Elem::Partial(25))], reply: &[f(24, Shape::Ptr, Elem::Struct(25))] };
pub static CREATE_IMAGE_VIEW: Command = Command { op: 57, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(26)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_IMAGE_VIEW: Command = Command { op: 58, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_SHADER_MODULE: Command = Command { op: 59, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(27)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_SHADER_MODULE: Command = Command { op: 60, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_PIPELINE_CACHE: Command = Command { op: 61, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(28)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_PIPELINE_CACHE: Command = Command { op: 62, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_PIPELINE_CACHE_DATA: Command = Command { op: 63, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Word(8)), f(24, Shape::Array(Count::Behind(16, 8)), Elem::Blank)], reply: &[f(16, Shape::Ptr, Elem::Word(8)), f(24, Shape::Array(Count::Behind(16, 8)), Elem::Word(1))] };
pub static MERGE_PIPELINE_CACHES: Command = Command { op: 64, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id)], reply: &[] };
pub static CREATE_GRAPHICS_PIPELINES: Command = Command { op: 65, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(29)), f(32, Shape::Null, Elem::Blank), f(40, Shape::Array(Count::Field(16, 4)), Elem::New)], reply: &[f(40, Shape::Array(Count::Field(16, 4)), Elem::New)] };
pub static CREATE_COMPUTE_PIPELINES: Command = Command { op: 66, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(30)), f(32, Shape::Null, Elem::Blank), f(40, Shape::Array(Count::Field(16, 4)), Elem::New)], reply: &[f(40, Shape::Array(Count::Field(16, 4)), Elem::New)] };
pub static DESTROY_PIPELINE: Command = Command { op: 67, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_PIPELINE_LAYOUT: Command = Command { op: 68, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(31)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_PIPELINE_LAYOUT: Command = Command { op: 69, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_SAMPLER: Command = Command { op: 70, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(32)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_SAMPLER: Command = Command { op: 71, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_DESCRIPTOR_SET_LAYOUT: Command = Command { op: 72, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(33)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_DESCRIPTOR_SET_LAYOUT: Command = Command { op: 73, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_DESCRIPTOR_POOL: Command = Command { op: 74, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(34)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_DESCRIPTOR_POOL: Command = Command { op: 75, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static RESET_DESCRIPTOR_POOL: Command = Command { op: 76, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static ALLOCATE_DESCRIPTOR_SETS: Command = Command { op: 77, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(35)), f(16, Shape::Array(Count::Inside(8, 24)), Elem::New)], reply: &[f(16, Shape::Array(Count::Inside(8, 24)), Elem::New)] };
pub static FREE_DESCRIPTOR_SETS: Command = Command { op: 78, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id)], reply: &[] };
pub static UPDATE_DESCRIPTOR_SETS: Command = Command { op: 79, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(36)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(37))], reply: &[] };
pub static CREATE_FRAMEBUFFER: Command = Command { op: 80, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(38)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_FRAMEBUFFER: Command = Command { op: 81, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_RENDER_PASS: Command = Command { op: 82, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(39)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_RENDER_PASS: Command = Command { op: 83, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_RENDER_AREA_GRANULARITY: Command = Command { op: 84, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Partial(40))], reply: &[f(16, Shape::Ptr, Elem::Struct(40))] };
pub static CREATE_COMMAND_POOL: Command = Command { op: 85, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(41)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_COMMAND_POOL: Command = Command { op: 86, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static RESET_COMMAND_POOL: Command = Command { op: 87, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static ALLOCATE_COMMAND_BUFFERS: Command = Command { op: 88, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(42)), f(16, Shape::Array(Count::Inside(8, 28)), Elem::Object)], reply: &[f(16, Shape::Array(Count::Inside(8, 28)), Elem::New)] };
pub static FREE_COMMAND_BUFFERS: Command = Command { op: 89, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Object)], reply: &[] };
pub static BEGIN_COMMAND_BUFFER: Command = Command { op: 90, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(43))], reply: &[] };
pub static END_COMMAND_BUFFER: Command = Command { op: 91, returns: 4, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static RESET_COMMAND_BUFFER: Command = Command { op: 92, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_BIND_PIPELINE: Command = Command { op: 93, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Id)], reply: &[] };
pub static CMD_SET_VIEWPORT: Command = Command { op: 94, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(44))], reply: &[] };
pub static CMD_SET_SCISSOR: Command = Command { op: 95, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(45))], reply: &[] };
pub static CMD_SET_LINE_WIDTH: Command = Command { op: 96, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_BIAS: Command = Command { op: 97, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_BLEND_CONSTANTS: Command = Command { op: 98, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Fixed(4), Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_BOUNDS: Command = Command { op: 99, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_STENCIL_COMPARE_MASK: Command = Command { op: 100, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_STENCIL_WRITE_MASK: Command = Command { op: 101, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_STENCIL_REFERENCE: Command = Command { op: 102, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_BIND_DESCRIPTOR_SETS: Command = Command { op: 103, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Id), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Word(4))], reply: &[] };
pub static CMD_BIND_INDEX_BUFFER: Command = Command { op: 104, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_BIND_VERTEX_BUFFERS: Command = Command { op: 105, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], reply: &[] };
pub static CMD_DRAW: Command = Command { op: 106, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_INDEXED: Command = Command { op: 107, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_INDIRECT: Command = Command { op: 108, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_INDEXED_INDIRECT: Command = Command { op: 109, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DISPATCH: Command = Command { op: 110, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DISPATCH_INDIRECT: Command = Command { op: 111, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8))], reply: &[] };
pub static CMD_COPY_BUFFER: Command = Command { op: 112, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(46))], reply: &[] };
pub static CMD_COPY_IMAGE: Command = Command { op: 113, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(47))], reply: &[] };
pub static CMD_BLIT_IMAGE: Command = Command { op: 114, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(48)), f(56, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_COPY_BUFFER_TO_IMAGE: Command = Command { op: 115, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(49))], reply: &[] };
pub static CMD_COPY_IMAGE_TO_BUFFER: Command = Command { op: 116, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(49))], reply: &[] };
pub static CMD_UPDATE_BUFFER: Command = Command { op: 117, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::Array(Count::Field(24, 8)), Elem::Word(1))], reply: &[] };
pub static CMD_FILL_BUFFER: Command = Command { op: 118, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_CLEAR_COLOR_IMAGE: Command = Command { op: 119, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(50)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(51))], reply: &[] };
pub static CMD_CLEAR_DEPTH_STENCIL_IMAGE: Command = Command { op: 120, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Ptr, Elem::Struct(52)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(51))], reply: &[] };
pub static CMD_CLEAR_ATTACHMENTS: Command = Command { op: 121, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(53)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(54))], reply: &[] };
pub static CMD_RESOLVE_IMAGE: Command = Command { op: 122, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(55))], reply: &[] };
pub static CMD_SET_EVENT: Command = Command { op: 123, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_RESET_EVENT: Command = Command { op: 124, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_WAIT_EVENTS: Command = Command { op: 125, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Array(Count::Field(40, 4)), Elem::Struct(56)), f(56, Shape::One, Elem::Word(4)), f(64, Shape::Array(Count::Field(56, 4)), Elem::Struct(57)), f(72, Shape::One, Elem::Word(4)), f(80, Shape::Array(Count::Field(72, 4)), Elem::Struct(58))], reply: &[] };
pub static CMD_PIPELINE_BARRIER: Command = Command { op: 126, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(56)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::Array(Count::Field(48, 4)), Elem::Struct(57)), f(64, Shape::One, Elem::Word(4)), f(72, Shape::Array(Count::Field(64, 4)), Elem::Struct(58))], reply: &[] };
pub static CMD_BEGIN_QUERY: Command = Command { op: 127, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_END_QUERY: Command = Command { op: 128, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_RESET_QUERY_POOL: Command = Command { op: 129, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_WRITE_TIMESTAMP: Command = Command { op: 130, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_COPY_QUERY_POOL_RESULTS: Command = Command { op: 131, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(8)), f(48, Shape::One, Elem::Word(8)), f(56, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_PUSH_CONSTANTS: Command = Command { op: 132, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Word(1))], reply: &[] };
pub static CMD_BEGIN_RENDER_PASS: Command = Command { op: 133, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(59)), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_NEXT_SUBPASS: Command = Command { op: 134, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_END_RENDER_PASS: Command = Command { op: 135, returns: 0, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static CMD_EXECUTE_COMMANDS: Command = Command { op: 136, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Object)], reply: &[] };
pub static ENUMERATE_INSTANCE_VERSION: Command = Command { op: 137, returns: 4, request: &[f(0, Shape::Ptr, Elem::Blank)], reply: &[f(0, Shape::Ptr, Elem::Word(4))] };
pub static BIND_BUFFER_MEMORY2: Command = Command { op: 138, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(60))], reply: &[] };
pub static BIND_IMAGE_MEMORY2: Command = Command { op: 139, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(61))], reply: &[] };
pub static GET_DEVICE_GROUP_PEER_MEMORY_FEATURES: Command = Command { op: 140, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Ptr, Elem::Blank)], reply: &[f(32, Shape::Ptr, Elem::Word(4))] };
pub static CMD_SET_DEVICE_MASK: Command = Command { op: 141, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DISPATCH_BASE: Command = Command { op: 142, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], reply: &[] };
pub static ENUMERATE_PHYSICAL_DEVICE_GROUPS: Command = Command { op: 143, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(62))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(62))] };
pub static GET_IMAGE_MEMORY_REQUIREMENTS2: Command = Command { op: 144, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(63)), f(16, Shape::Ptr, Elem::Partial(64))], reply: &[f(16, Shape::Ptr, Elem::Struct(64))] };
pub static GET_BUFFER_MEMORY_REQUIREMENTS2: Command = Command { op: 145, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(65)), f(16, Shape::Ptr, Elem::Partial(64))], reply: &[f(16, Shape::Ptr, Elem::Struct(64))] };
pub static GET_IMAGE_SPARSE_MEMORY_REQUIREMENTS2: Command = Command { op: 146, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(66)), f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Partial(67))], reply: &[f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Struct(67))] };
pub static GET_PHYSICAL_DEVICE_FEATURES2: Command = Command { op: 147, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(68))], reply: &[f(8, Shape::Ptr, Elem::Struct(68))] };
pub static GET_PHYSICAL_DEVICE_PROPERTIES2: Command = Command { op: 148, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(69))], reply: &[f(8, Shape::Ptr, Elem::Struct(69))] };
pub static GET_PHYSICAL_DEVICE_FORMAT_PROPERTIES2: Command = Command { op: 149, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Ptr, Elem::Partial(70))], reply: &[f(16, Shape::Ptr, Elem::Struct(70))] };
pub static GET_PHYSICAL_DEVICE_IMAGE_FORMAT_PROPERTIES2: Command = Command { op: 150, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(71)), f(16, Shape::Ptr, Elem::Partial(72))], reply: &[f(16, Shape::Ptr, Elem::Struct(72))] };
pub static GET_PHYSICAL_DEVICE_QUEUE_FAMILY_PROPERTIES2: Command = Command { op: 151, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(73))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(73))] };
pub static GET_PHYSICAL_DEVICE_MEMORY_PROPERTIES2: Command = Command { op: 152, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Partial(74))], reply: &[f(8, Shape::Ptr, Elem::Struct(74))] };
pub static GET_PHYSICAL_DEVICE_SPARSE_IMAGE_FORMAT_PROPERTIES2: Command = Command { op: 153, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(75)), f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Partial(76))], reply: &[f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Struct(76))] };
pub static TRIM_COMMAND_POOL: Command = Command { op: 154, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_DEVICE_QUEUE2: Command = Command { op: 155, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(77)), f(16, Shape::Ptr, Elem::Object)], reply: &[f(16, Shape::Ptr, Elem::New)] };
pub static CREATE_SAMPLER_YCBCR_CONVERSION: Command = Command { op: 156, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(78)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_SAMPLER_YCBCR_CONVERSION: Command = Command { op: 157, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static CREATE_DESCRIPTOR_UPDATE_TEMPLATE: Command = Command { op: 158, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(79)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_DESCRIPTOR_UPDATE_TEMPLATE: Command = Command { op: 159, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_PHYSICAL_DEVICE_EXTERNAL_BUFFER_PROPERTIES: Command = Command { op: 161, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(80)), f(16, Shape::Ptr, Elem::Partial(81))], reply: &[f(16, Shape::Ptr, Elem::Struct(81))] };
pub static GET_PHYSICAL_DEVICE_EXTERNAL_FENCE_PROPERTIES: Command = Command { op: 162, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(82)), f(16, Shape::Ptr, Elem::Partial(83))], reply: &[f(16, Shape::Ptr, Elem::Struct(83))] };
pub static GET_PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_PROPERTIES: Command = Command { op: 163, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(84)), f(16, Shape::Ptr, Elem::Partial(85))], reply: &[f(16, Shape::Ptr, Elem::Struct(85))] };
pub static GET_DESCRIPTOR_SET_LAYOUT_SUPPORT: Command = Command { op: 164, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(33)), f(16, Shape::Ptr, Elem::Partial(86))], reply: &[f(16, Shape::Ptr, Elem::Struct(86))] };
pub static CMD_DRAW_INDIRECT_COUNT: Command = Command { op: 165, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_INDEXED_INDIRECT_COUNT: Command = Command { op: 166, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], reply: &[] };
pub static CREATE_RENDER_PASS2: Command = Command { op: 167, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(87)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static CMD_BEGIN_RENDER_PASS2: Command = Command { op: 168, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(59)), f(16, Shape::Ptr, Elem::Struct(88))], reply: &[] };
pub static CMD_NEXT_SUBPASS2: Command = Command { op: 169, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(88)), f(16, Shape::Ptr, Elem::Struct(89))], reply: &[] };
pub static CMD_END_RENDER_PASS2: Command = Command { op: 170, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(89))], reply: &[] };
pub static RESET_QUERY_POOL: Command = Command { op: 171, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_SEMAPHORE_COUNTER_VALUE: Command = Command { op: 172, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Blank)], reply: &[f(16, Shape::Ptr, Elem::Word(8))] };
pub static WAIT_SEMAPHORES: Command = Command { op: 173, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(90)), f(16, Shape::One, Elem::Word(8))], reply: &[] };
pub static SIGNAL_SEMAPHORE: Command = Command { op: 174, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(91))], reply: &[] };
pub static GET_BUFFER_DEVICE_ADDRESS: Command = Command { op: 175, returns: 8, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(92))], reply: &[] };
pub static GET_BUFFER_OPAQUE_CAPTURE_ADDRESS: Command = Command { op: 176, returns: 8, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(92))], reply: &[] };
pub static GET_DEVICE_MEMORY_OPAQUE_CAPTURE_ADDRESS: Command = Command { op: 177, returns: 8, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(93))], reply: &[] };
pub static CMD_BIND_TRANSFORM_FEEDBACK_BUFFERS_EXT: Command = Command { op: 181, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(8)), f(40, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], reply: &[] };
pub static CMD_BEGIN_TRANSFORM_FEEDBACK_EXT: Command = Command { op: 182, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], reply: &[] };
pub static CMD_END_TRANSFORM_FEEDBACK_EXT: Command = Command { op: 183, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], reply: &[] };
pub static CMD_BEGIN_QUERY_INDEXED_EXT: Command = Command { op: 184, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_END_QUERY_INDEXED_EXT: Command = Command { op: 185, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_INDIRECT_BYTE_COUNT_EXT: Command = Command { op: 186, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_IMAGE_DRM_FORMAT_MODIFIER_PROPERTIES_EXT: Command = Command { op: 187, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Partial(94))], reply: &[f(16, Shape::Ptr, Elem::Struct(94))] };
pub static GET_PHYSICAL_DEVICE_TOOL_PROPERTIES: Command = Command { op: 196, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(95))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(95))] };
pub static CREATE_PRIVATE_DATA_SLOT: Command = Command { op: 197, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(96)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_PRIVATE_DATA_SLOT: Command = Command { op: 198, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static SET_PRIVATE_DATA: Command = Command { op: 199, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Id), f(32, Shape::One, Elem::Word(8))], reply: &[] };
pub static GET_PRIVATE_DATA: Command = Command { op: 200, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Id), f(32, Shape::Ptr, Elem::Blank)], reply: &[f(32, Shape::Ptr, Elem::Word(8))] };
pub static CMD_SET_EVENT2: Command = Command { op: 201, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Struct(97))], reply: &[] };
pub static CMD_RESET_EVENT2: Command = Command { op: 202, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8))], reply: &[] };
pub static CMD_WAIT_EVENTS2: Command = Command { op: 203, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id), f(24, Shape::Array(Count::Field(8, 4)), Elem::Struct(97))], reply: &[] };
pub static CMD_PIPELINE_BARRIER2: Command = Command { op: 204, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(97))], reply: &[] };
pub static CMD_WRITE_TIMESTAMP2: Command = Command { op: 205, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(8)), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static QUEUE_SUBMIT2: Command = Command { op: 206, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(98)), f(24, Shape::One, Elem::Id)], reply: &[] };
pub static CMD_COPY_BUFFER2: Command = Command { op: 207, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(99))], reply: &[] };
pub static CMD_COPY_IMAGE2: Command = Command { op: 208, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(100))], reply: &[] };
pub static CMD_COPY_BUFFER_TO_IMAGE2: Command = Command { op: 209, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(101))], reply: &[] };
pub static CMD_COPY_IMAGE_TO_BUFFER2: Command = Command { op: 210, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(102))], reply: &[] };
pub static CMD_BLIT_IMAGE2: Command = Command { op: 211, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(103))], reply: &[] };
pub static CMD_RESOLVE_IMAGE2: Command = Command { op: 212, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(104))], reply: &[] };
pub static CMD_BEGIN_RENDERING: Command = Command { op: 213, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(105))], reply: &[] };
pub static CMD_END_RENDERING: Command = Command { op: 214, returns: 0, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static CMD_SET_CULL_MODE: Command = Command { op: 215, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_FRONT_FACE: Command = Command { op: 216, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_PRIMITIVE_TOPOLOGY: Command = Command { op: 217, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_VIEWPORT_WITH_COUNT: Command = Command { op: 218, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(44))], reply: &[] };
pub static CMD_SET_SCISSOR_WITH_COUNT: Command = Command { op: 219, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(45))], reply: &[] };
pub static CMD_BIND_VERTEX_BUFFERS2: Command = Command { op: 220, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Id), f(32, Shape::Array(Count::Field(16, 4)), Elem::Word(8)), f(40, Shape::Array(Count::Field(16, 4)), Elem::Word(8)), f(48, Shape::Array(Count::Field(16, 4)), Elem::Word(8))], reply: &[] };
pub static CMD_SET_DEPTH_TEST_ENABLE: Command = Command { op: 221, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_WRITE_ENABLE: Command = Command { op: 222, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_COMPARE_OP: Command = Command { op: 223, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_BOUNDS_TEST_ENABLE: Command = Command { op: 224, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_STENCIL_TEST_ENABLE: Command = Command { op: 225, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_STENCIL_OP: Command = Command { op: 226, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_RASTERIZER_DISCARD_ENABLE: Command = Command { op: 227, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_BIAS_ENABLE: Command = Command { op: 228, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_PRIMITIVE_RESTART_ENABLE: Command = Command { op: 229, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_DEVICE_BUFFER_MEMORY_REQUIREMENTS: Command = Command { op: 230, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(106)), f(16, Shape::Ptr, Elem::Partial(64))], reply: &[f(16, Shape::Ptr, Elem::Struct(64))] };
pub static GET_DEVICE_IMAGE_MEMORY_REQUIREMENTS: Command = Command { op: 231, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(107)), f(16, Shape::Ptr, Elem::Partial(64))], reply: &[f(16, Shape::Ptr, Elem::Struct(64))] };
pub static GET_DEVICE_IMAGE_SPARSE_MEMORY_REQUIREMENTS: Command = Command { op: 232, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(107)), f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Partial(67))], reply: &[f(16, Shape::Ptr, Elem::Word(4)), f(24, Shape::Array(Count::Behind(16, 4)), Elem::Struct(67))] };
pub static CMD_SET_PATCH_CONTROL_POINTS_EXT: Command = Command { op: 233, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_LOGIC_OP_EXT: Command = Command { op: 234, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_PHYSICAL_DEVICE_CALIBRATEABLE_TIME_DOMAINS_KHR: Command = Command { op: 235, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Blank)], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Word(4))] };
pub static GET_CALIBRATED_TIMESTAMPS_KHR: Command = Command { op: 236, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(108)), f(24, Shape::Array(Count::Field(8, 4)), Elem::Blank), f(32, Shape::Ptr, Elem::Blank)], reply: &[f(24, Shape::Array(Count::Field(8, 4)), Elem::Word(8)), f(32, Shape::Ptr, Elem::Word(8))] };
pub static CMD_SET_LINE_STIPPLE: Command = Command { op: 237, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(2))], reply: &[] };
pub static CMD_BEGIN_CONDITIONAL_RENDERING_EXT: Command = Command { op: 240, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(109))], reply: &[] };
pub static CMD_END_CONDITIONAL_RENDERING_EXT: Command = Command { op: 241, returns: 0, request: &[f(0, Shape::One, Elem::Object)], reply: &[] };
pub static CMD_DRAW_MULTI_EXT: Command = Command { op: 247, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(110)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_DRAW_MULTI_INDEXED_EXT: Command = Command { op: 248, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(111)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::Ptr, Elem::Word(4))], reply: &[] };
pub static CMD_PUSH_DESCRIPTOR_SET: Command = Command { op: 249, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(4)), f(40, Shape::Array(Count::Field(32, 4)), Elem::Struct(36))], reply: &[] };
pub static CMD_SET_COLOR_WRITE_ENABLE_EXT: Command = Command { op: 254, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Word(4))], reply: &[] };
pub static CMD_SET_VERTEX_INPUT_EXT: Command = Command { op: 255, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(112)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(113))], reply: &[] };
pub static CMD_SET_TESSELLATION_DOMAIN_ORIGIN_EXT: Command = Command { op: 256, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_CLAMP_ENABLE_EXT: Command = Command { op: 257, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_POLYGON_MODE_EXT: Command = Command { op: 258, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_RASTERIZATION_SAMPLES_EXT: Command = Command { op: 259, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_SAMPLE_MASK_EXT: Command = Command { op: 260, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Mask(8)), Elem::Word(4))], reply: &[] };
pub static CMD_SET_ALPHA_TO_COVERAGE_ENABLE_EXT: Command = Command { op: 261, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_ALPHA_TO_ONE_ENABLE_EXT: Command = Command { op: 262, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_LOGIC_OP_ENABLE_EXT: Command = Command { op: 263, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_COLOR_BLEND_ENABLE_EXT: Command = Command { op: 264, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], reply: &[] };
pub static CMD_SET_COLOR_BLEND_EQUATION_EXT: Command = Command { op: 265, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(114))], reply: &[] };
pub static CMD_SET_COLOR_WRITE_MASK_EXT: Command = Command { op: 266, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Word(4))], reply: &[] };
pub static CMD_SET_RASTERIZATION_STREAM_EXT: Command = Command { op: 267, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_CONSERVATIVE_RASTERIZATION_MODE_EXT: Command = Command { op: 268, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_EXTRA_PRIMITIVE_OVERESTIMATION_SIZE_EXT: Command = Command { op: 269, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_CLIP_ENABLE_EXT: Command = Command { op: 270, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_SAMPLE_LOCATIONS_ENABLE_EXT: Command = Command { op: 271, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_COLOR_BLEND_ADVANCED_EXT: Command = Command { op: 272, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::One, Elem::Word(4)), f(24, Shape::Array(Count::Field(16, 4)), Elem::Struct(115))], reply: &[] };
pub static CMD_SET_PROVOKING_VERTEX_MODE_EXT: Command = Command { op: 273, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_LINE_RASTERIZATION_MODE_EXT: Command = Command { op: 274, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_LINE_STIPPLE_ENABLE_EXT: Command = Command { op: 275, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_CLIP_NEGATIVE_ONE_TO_ONE_EXT: Command = Command { op: 276, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATES_KHR: Command = Command { op: 277, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Partial(116))], reply: &[f(8, Shape::Ptr, Elem::Word(4)), f(16, Shape::Array(Count::Behind(8, 4)), Elem::Struct(116))] };
pub static CMD_SET_FRAGMENT_SHADING_RATE_KHR: Command = Command { op: 278, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(40)), f(16, Shape::Fixed(2), Elem::Word(4))], reply: &[] };
pub static CMD_BIND_INDEX_BUFFER2: Command = Command { op: 279, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(8)), f(24, Shape::One, Elem::Word(8)), f(32, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_RENDERING_AREA_GRANULARITY: Command = Command { op: 280, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(117)), f(16, Shape::Ptr, Elem::Partial(40))], reply: &[f(16, Shape::Ptr, Elem::Struct(40))] };
pub static GET_DEVICE_IMAGE_SUBRESOURCE_LAYOUT: Command = Command { op: 281, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(118)), f(16, Shape::Ptr, Elem::Partial(119))], reply: &[f(16, Shape::Ptr, Elem::Struct(119))] };
pub static GET_IMAGE_SUBRESOURCE_LAYOUT2: Command = Command { op: 282, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Struct(120)), f(24, Shape::Ptr, Elem::Partial(119))], reply: &[f(24, Shape::Ptr, Elem::Struct(119))] };
pub static CMD_SET_SAMPLE_LOCATIONS_EXT: Command = Command { op: 283, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(121))], reply: &[] };
pub static GET_PHYSICAL_DEVICE_MULTISAMPLE_PROPERTIES_EXT: Command = Command { op: 284, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Ptr, Elem::Partial(122))], reply: &[f(16, Shape::Ptr, Elem::Struct(122))] };
pub static UNMAP_MEMORY2: Command = Command { op: 286, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(123))], reply: &[] };
pub static CMD_SET_RENDERING_ATTACHMENT_LOCATIONS: Command = Command { op: 287, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(124))], reply: &[] };
pub static CMD_SET_RENDERING_INPUT_ATTACHMENT_INDICES: Command = Command { op: 288, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(125))], reply: &[] };
pub static CMD_BIND_DESCRIPTOR_SETS2: Command = Command { op: 289, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(126))], reply: &[] };
pub static CMD_PUSH_CONSTANTS2: Command = Command { op: 290, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(127))], reply: &[] };
pub static CMD_PUSH_DESCRIPTOR_SET2: Command = Command { op: 291, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(128))], reply: &[] };
pub static COPY_IMAGE_TO_IMAGE: Command = Command { op: 295, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(129))], reply: &[] };
pub static TRANSITION_IMAGE_LAYOUT: Command = Command { op: 296, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Struct(130))], reply: &[] };
pub static CREATE_DEFERRED_OPERATION_KHR: Command = Command { op: 299, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Null, Elem::Blank), f(16, Shape::Ptr, Elem::New)], reply: &[f(16, Shape::Ptr, Elem::New)] };
pub static DESTROY_DEFERRED_OPERATION_KHR: Command = Command { op: 300, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static GET_DEFERRED_OPERATION_MAX_CONCURRENCY_KHR: Command = Command { op: 301, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static GET_DEFERRED_OPERATION_RESULT_KHR: Command = Command { op: 302, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static DEFERRED_OPERATION_JOIN_KHR: Command = Command { op: 303, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id)], reply: &[] };
pub static CREATE_ACCELERATION_STRUCTURE_KHR: Command = Command { op: 304, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(131)), f(16, Shape::Null, Elem::Blank), f(24, Shape::Ptr, Elem::New)], reply: &[f(24, Shape::Ptr, Elem::New)] };
pub static DESTROY_ACCELERATION_STRUCTURE_KHR: Command = Command { op: 305, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Null, Elem::Blank)], reply: &[] };
pub static COPY_ACCELERATION_STRUCTURE_KHR: Command = Command { op: 309, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::Ptr, Elem::Struct(133))], reply: &[] };
pub static WRITE_ACCELERATION_STRUCTURES_PROPERTIES_KHR: Command = Command { op: 312, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::Array(Count::Field(32, 8)), Elem::Blank), f(48, Shape::One, Elem::Word(8))], reply: &[f(40, Shape::Array(Count::Field(32, 8)), Elem::Word(1))] };
pub static CMD_COPY_ACCELERATION_STRUCTURE_KHR: Command = Command { op: 313, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(133))], reply: &[] };
pub static CMD_COPY_ACCELERATION_STRUCTURE_TO_MEMORY_KHR: Command = Command { op: 314, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(134))], reply: &[] };
pub static CMD_COPY_MEMORY_TO_ACCELERATION_STRUCTURE_KHR: Command = Command { op: 315, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(135))], reply: &[] };
pub static GET_ACCELERATION_STRUCTURE_DEVICE_ADDRESS_KHR: Command = Command { op: 316, returns: 8, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(136))], reply: &[] };
pub static CMD_WRITE_ACCELERATION_STRUCTURES_PROPERTIES_KHR: Command = Command { op: 317, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Array(Count::Field(8, 4)), Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Id), f(40, Shape::One, Elem::Word(4))], reply: &[] };
pub static GET_DEVICE_ACCELERATION_STRUCTURE_COMPATIBILITY_KHR: Command = Command { op: 318, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(137)), f(16, Shape::Ptr, Elem::Blank)], reply: &[f(16, Shape::Ptr, Elem::Word(4))] };
pub static CMD_TRACE_RAYS_KHR: Command = Command { op: 320, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(139)), f(16, Shape::Ptr, Elem::Struct(139)), f(24, Shape::Ptr, Elem::Struct(139)), f(32, Shape::Ptr, Elem::Struct(139)), f(40, Shape::One, Elem::Word(4)), f(48, Shape::One, Elem::Word(4)), f(56, Shape::One, Elem::Word(4))], reply: &[] };
pub static CREATE_RAY_TRACING_PIPELINES_KHR: Command = Command { op: 321, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Id), f(24, Shape::One, Elem::Word(4)), f(32, Shape::Array(Count::Field(24, 4)), Elem::Struct(140)), f(40, Shape::Null, Elem::Blank), f(48, Shape::Array(Count::Field(24, 4)), Elem::New)], reply: &[f(48, Shape::Array(Count::Field(24, 4)), Elem::New)] };
pub static GET_RAY_TRACING_SHADER_GROUP_HANDLES_KHR: Command = Command { op: 322, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::Array(Count::Field(32, 8)), Elem::Blank)], reply: &[f(40, Shape::Array(Count::Field(32, 8)), Elem::Word(1))] };
pub static GET_RAY_TRACING_CAPTURE_REPLAY_SHADER_GROUP_HANDLES_KHR: Command = Command { op: 323, returns: 4, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4)), f(32, Shape::One, Elem::Word(8)), f(40, Shape::Array(Count::Field(32, 8)), Elem::Blank)], reply: &[f(40, Shape::Array(Count::Field(32, 8)), Elem::Word(1))] };
pub static CMD_TRACE_RAYS_INDIRECT_KHR: Command = Command { op: 324, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(139)), f(16, Shape::Ptr, Elem::Struct(139)), f(24, Shape::Ptr, Elem::Struct(139)), f(32, Shape::Ptr, Elem::Struct(139)), f(40, Shape::One, Elem::Word(8))], reply: &[] };
pub static GET_RAY_TRACING_SHADER_GROUP_STACK_SIZE_KHR: Command = Command { op: 325, returns: 8, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Id), f(16, Shape::One, Elem::Word(4)), f(24, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_RAY_TRACING_PIPELINE_STACK_SIZE_KHR: Command = Command { op: 326, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_TRACE_RAYS_INDIRECT2_KHR: Command = Command { op: 327, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(8))], reply: &[] };
pub static CMD_SET_DEPTH_BIAS2_EXT: Command = Command { op: 328, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::Ptr, Elem::Struct(141))], reply: &[] };
pub static CMD_SET_ATTACHMENT_FEEDBACK_LOOP_ENABLE_EXT: Command = Command { op: 329, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4))], reply: &[] };
pub static CMD_SET_DEPTH_CLAMP_RANGE_EXT: Command = Command { op: 330, returns: 0, request: &[f(0, Shape::One, Elem::Object), f(8, Shape::One, Elem::Word(4)), f(16, Shape::Ptr, Elem::Struct(142))], reply: &[] };

/// Extensões do dispositivo que o protocolo transporta e a `vulkan-1.dll` atende.
pub static EXTENSIONS: &[&str] = &["VK_ARM_rasterization_order_attachment_access", "VK_EXT_4444_formats", "VK_EXT_attachment_feedback_loop_dynamic_state", "VK_EXT_attachment_feedback_loop_layout", "VK_EXT_blend_operation_advanced", "VK_EXT_border_color_swizzle", "VK_EXT_buffer_device_address", "VK_EXT_calibrated_timestamps", "VK_EXT_color_write_enable", "VK_EXT_command_serialization", "VK_EXT_conditional_rendering", "VK_EXT_conservative_rasterization", "VK_EXT_custom_border_color", "VK_EXT_depth_bias_control", "VK_EXT_depth_clamp_control", "VK_EXT_depth_clamp_zero_one", "VK_EXT_depth_clip_control", "VK_EXT_depth_clip_enable", "VK_EXT_depth_range_unrestricted", "VK_EXT_descriptor_indexing", "VK_EXT_dynamic_rendering_unused_attachments", "VK_EXT_extended_dynamic_state", "VK_EXT_extended_dynamic_state2", "VK_EXT_extended_dynamic_state3", "VK_EXT_external_memory_acquire_unmodified", "VK_EXT_filter_cubic", "VK_EXT_fragment_shader_interlock", "VK_EXT_global_priority", "VK_EXT_global_priority_query", "VK_EXT_graphics_pipeline_library", "VK_EXT_host_query_reset", "VK_EXT_image_2d_view_of_3d", "VK_EXT_image_robustness", "VK_EXT_image_sliced_view_of_3d", "VK_EXT_image_view_min_lod", "VK_EXT_index_type_uint8", "VK_EXT_inline_uniform_block", "VK_EXT_legacy_dithering", "VK_EXT_legacy_vertex_attributes", "VK_EXT_line_rasterization", "VK_EXT_load_store_op_none", "VK_EXT_memory_budget", "VK_EXT_multi_draw", "VK_EXT_multisampled_render_to_single_sampled", "VK_EXT_mutable_descriptor_type", "VK_EXT_nested_command_buffer", "VK_EXT_non_seamless_cube_map", "VK_EXT_pci_bus_info", "VK_EXT_pipeline_creation_cache_control", "VK_EXT_pipeline_creation_feedback", "VK_EXT_pipeline_library_group_handles", "VK_EXT_pipeline_protected_access", "VK_EXT_pipeline_robustness", "VK_EXT_post_depth_coverage", "VK_EXT_primitive_topology_list_restart", "VK_EXT_primitives_generated_query", "VK_EXT_private_data", "VK_EXT_provoking_vertex", "VK_EXT_queue_family_foreign", "VK_EXT_rasterization_order_attachment_access", "VK_EXT_robustness2", "VK_EXT_sample_locations", "VK_EXT_sampler_filter_minmax", "VK_EXT_scalar_block_layout", "VK_EXT_separate_stencil_usage", "VK_EXT_shader_atomic_float", "VK_EXT_shader_atomic_float2", "VK_EXT_shader_demote_to_helper_invocation", "VK_EXT_shader_image_atomic_int64", "VK_EXT_shader_replicated_composites", "VK_EXT_shader_stencil_export", "VK_EXT_shader_subgroup_ballot", "VK_EXT_shader_subgroup_vote", "VK_EXT_shader_viewport_index_layer", "VK_EXT_subgroup_size_control", "VK_EXT_texel_buffer_alignment", "VK_EXT_texture_compression_astc_hdr", "VK_EXT_transform_feedback", "VK_EXT_vertex_attribute_divisor", "VK_EXT_vertex_input_dynamic_state", "VK_EXT_ycbcr_2plane_444_formats", "VK_EXT_ycbcr_image_arrays", "VK_GOOGLE_decorate_string", "VK_GOOGLE_hlsl_functionality1", "VK_GOOGLE_user_type", "VK_IMG_filter_cubic", "VK_KHR_16bit_storage", "VK_KHR_8bit_storage", "VK_KHR_bind_memory2", "VK_KHR_buffer_device_address", "VK_KHR_calibrated_timestamps", "VK_KHR_compute_shader_derivatives", "VK_KHR_copy_commands2", "VK_KHR_create_renderpass2", "VK_KHR_dedicated_allocation", "VK_KHR_deferred_host_operations", "VK_KHR_depth_clamp_zero_one", "VK_KHR_depth_stencil_resolve", "VK_KHR_descriptor_update_template", "VK_KHR_device_group", "VK_KHR_device_group_creation", "VK_KHR_draw_indirect_count", "VK_KHR_driver_properties", "VK_KHR_dynamic_rendering", "VK_KHR_dynamic_rendering_local_read", "VK_KHR_external_fence", "VK_KHR_external_fence_capabilities", "VK_KHR_external_memory", "VK_KHR_external_memory_capabilities", "VK_KHR_external_semaphore", "VK_KHR_external_semaphore_capabilities", "VK_KHR_format_feature_flags2", "VK_KHR_fragment_shader_barycentric", "VK_KHR_fragment_shading_rate", "VK_KHR_get_memory_requirements2", "VK_KHR_get_physical_device_properties2", "VK_KHR_global_priority", "VK_KHR_image_format_list", "VK_KHR_imageless_framebuffer", "VK_KHR_index_type_uint8", "VK_KHR_line_rasterization", "VK_KHR_load_store_op_none", "VK_KHR_maintenance1", "VK_KHR_maintenance2", "VK_KHR_maintenance3", "VK_KHR_maintenance4", "VK_KHR_maintenance5", "VK_KHR_maintenance6", "VK_KHR_maintenance7", "VK_KHR_map_memory2", "VK_KHR_multiview", "VK_KHR_pipeline_library", "VK_KHR_push_descriptor", "VK_KHR_relaxed_block_layout", "VK_KHR_sampler_mirror_clamp_to_edge", "VK_KHR_sampler_ycbcr_conversion", "VK_KHR_separate_depth_stencil_layouts", "VK_KHR_shader_atomic_int64", "VK_KHR_shader_clock", "VK_KHR_shader_draw_parameters", "VK_KHR_shader_expect_assume", "VK_KHR_shader_float16_int8", "VK_KHR_shader_float_controls", "VK_KHR_shader_float_controls2", "VK_KHR_shader_integer_dot_product", "VK_KHR_shader_maximal_reconvergence", "VK_KHR_shader_non_semantic_info", "VK_KHR_shader_quad_control", "VK_KHR_shader_relaxed_extended_instruction", "VK_KHR_shader_subgroup_extended_types", "VK_KHR_shader_subgroup_rotate", "VK_KHR_shader_subgroup_uniform_control_flow", "VK_KHR_shader_terminate_invocation", "VK_KHR_spirv_1_4", "VK_KHR_storage_buffer_storage_class", "VK_KHR_synchronization2", "VK_KHR_timeline_semaphore", "VK_KHR_uniform_buffer_standard_layout", "VK_KHR_variable_pointers", "VK_KHR_vertex_attribute_divisor", "VK_KHR_vulkan_memory_model", "VK_KHR_workgroup_memory_explicit_layout", "VK_KHR_zero_initialize_workgroup_memory", "VK_NV_compute_shader_derivatives", "VK_VALVE_mutable_descriptor_type"];
