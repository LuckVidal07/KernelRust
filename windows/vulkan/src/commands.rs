// Gerado por ferramentas/gerar_vulkan.py. Não edite.
// Derivado do protocolo Venus do virglrenderer (Copyright 2020 Google LLC, licença MIT)
// e do registro do Vulkan (Copyright The Khronos Group Inc., licença Apache-2.0 ou MIT),
// versão 1.4.307.

use crate::calls::{ask, send};
use crate::record::record;
use venus::table;

#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFeatures(physical_device: u64, p_features: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_FEATURES, &[physical_device, p_features]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFormatProperties(physical_device: u64, format: u32, p_format_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_FORMAT_PROPERTIES, &[physical_device, format.into(), p_format_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceImageFormatProperties(physical_device: u64, format: u32, type_: u32, tiling: u32, usage: u32, flags: u32, p_image_format_properties: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PHYSICAL_DEVICE_IMAGE_FORMAT_PROPERTIES, &[physical_device, format.into(), type_.into(), tiling.into(), usage.into(), flags.into(), p_image_format_properties]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceProperties(physical_device: u64, p_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_PROPERTIES, &[physical_device, p_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceQueueFamilyProperties(physical_device: u64, p_queue_family_property_count: u64, p_queue_family_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_QUEUE_FAMILY_PROPERTIES, &[physical_device, p_queue_family_property_count, p_queue_family_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueSubmit(queue: u64, submit_count: u32, p_submits: u64, fence: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::QUEUE_SUBMIT, &[queue, submit_count.into(), p_submits, fence]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceMemoryCommitment(device: u64, memory: u64, p_committed_memory_in_bytes: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_MEMORY_COMMITMENT, &[device, memory, p_committed_memory_in_bytes]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindBufferMemory(device: u64, buffer: u64, memory: u64, memory_offset: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::BIND_BUFFER_MEMORY, &[device, buffer, memory, memory_offset]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindImageMemory(device: u64, image: u64, memory: u64, memory_offset: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::BIND_IMAGE_MEMORY, &[device, image, memory, memory_offset]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetBufferMemoryRequirements(device: u64, buffer: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_BUFFER_MEMORY_REQUIREMENTS, &[device, buffer, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageMemoryRequirements(device: u64, image: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_MEMORY_REQUIREMENTS, &[device, image, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageSparseMemoryRequirements(device: u64, image: u64, p_sparse_memory_requirement_count: u64, p_sparse_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_SPARSE_MEMORY_REQUIREMENTS, &[device, image, p_sparse_memory_requirement_count, p_sparse_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSparseImageFormatProperties(physical_device: u64, format: u32, type_: u32, samples: u32, usage: u32, tiling: u32, p_property_count: u64, p_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_SPARSE_IMAGE_FORMAT_PROPERTIES, &[physical_device, format.into(), type_.into(), samples.into(), usage.into(), tiling.into(), p_property_count, p_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueBindSparse(queue: u64, bind_info_count: u32, p_bind_info: u64, fence: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::QUEUE_BIND_SPARSE, &[queue, bind_info_count.into(), p_bind_info, fence]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateFence(device: u64, p_create_info: u64, p_allocator: u64, p_fence: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_FENCE, &[device, p_create_info, p_allocator, p_fence]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyFence(device: u64, fence: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_FENCE, &[device, fence, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetFences(device: u64, fence_count: u32, p_fences: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::RESET_FENCES, &[device, fence_count.into(), p_fences]); 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetFenceStatus(device: u64, fence: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_FENCE_STATUS, &[device, fence]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSemaphore(device: u64, p_create_info: u64, p_allocator: u64, p_semaphore: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_SEMAPHORE, &[device, p_create_info, p_allocator, p_semaphore]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySemaphore(device: u64, semaphore: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_SEMAPHORE, &[device, semaphore, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateEvent(device: u64, p_create_info: u64, p_allocator: u64, p_event: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_EVENT, &[device, p_create_info, p_allocator, p_event]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyEvent(device: u64, event: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_EVENT, &[device, event, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetEventStatus(device: u64, event: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_EVENT_STATUS, &[device, event]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkSetEvent(device: u64, event: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::SET_EVENT, &[device, event]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetEvent(device: u64, event: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::RESET_EVENT, &[device, event]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateQueryPool(device: u64, p_create_info: u64, p_allocator: u64, p_query_pool: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_QUERY_POOL, &[device, p_create_info, p_allocator, p_query_pool]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyQueryPool(device: u64, query_pool: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_QUERY_POOL, &[device, query_pool, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetQueryPoolResults(device: u64, query_pool: u64, first_query: u32, query_count: u32, data_size: u64, p_data: u64, stride: u64, flags: u32) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_QUERY_POOL_RESULTS, &[device, query_pool, first_query.into(), query_count.into(), data_size, p_data, stride, flags.into()]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateBuffer(device: u64, p_create_info: u64, p_allocator: u64, p_buffer: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_BUFFER, &[device, p_create_info, p_allocator, p_buffer]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyBuffer(device: u64, buffer: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_BUFFER, &[device, buffer, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateBufferView(device: u64, p_create_info: u64, p_allocator: u64, p_view: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_BUFFER_VIEW, &[device, p_create_info, p_allocator, p_view]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyBufferView(device: u64, buffer_view: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_BUFFER_VIEW, &[device, buffer_view, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateImage(device: u64, p_create_info: u64, p_allocator: u64, p_image: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_IMAGE, &[device, p_create_info, p_allocator, p_image]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyImage(device: u64, image: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_IMAGE, &[device, image, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageSubresourceLayout(device: u64, image: u64, p_subresource: u64, p_layout: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_SUBRESOURCE_LAYOUT, &[device, image, p_subresource, p_layout]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateShaderModule(device: u64, p_create_info: u64, p_allocator: u64, p_shader_module: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_SHADER_MODULE, &[device, p_create_info, p_allocator, p_shader_module]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyShaderModule(device: u64, shader_module: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_SHADER_MODULE, &[device, shader_module, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreatePipelineCache(device: u64, p_create_info: u64, p_allocator: u64, p_pipeline_cache: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_PIPELINE_CACHE, &[device, p_create_info, p_allocator, p_pipeline_cache]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPipelineCache(device: u64, pipeline_cache: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_PIPELINE_CACHE, &[device, pipeline_cache, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPipelineCacheData(device: u64, pipeline_cache: u64, p_data_size: u64, p_data: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PIPELINE_CACHE_DATA, &[device, pipeline_cache, p_data_size, p_data]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkMergePipelineCaches(device: u64, dst_cache: u64, src_cache_count: u32, p_src_caches: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::MERGE_PIPELINE_CACHES, &[device, dst_cache, src_cache_count.into(), p_src_caches]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateComputePipelines(device: u64, pipeline_cache: u64, create_info_count: u32, p_create_infos: u64, p_allocator: u64, p_pipelines: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_COMPUTE_PIPELINES, &[device, pipeline_cache, create_info_count.into(), p_create_infos, p_allocator, p_pipelines]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPipeline(device: u64, pipeline: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_PIPELINE, &[device, pipeline, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreatePipelineLayout(device: u64, p_create_info: u64, p_allocator: u64, p_pipeline_layout: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_PIPELINE_LAYOUT, &[device, p_create_info, p_allocator, p_pipeline_layout]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyPipelineLayout(device: u64, pipeline_layout: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_PIPELINE_LAYOUT, &[device, pipeline_layout, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDescriptorSetLayout(device: u64, p_create_info: u64, p_allocator: u64, p_set_layout: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_DESCRIPTOR_SET_LAYOUT, &[device, p_create_info, p_allocator, p_set_layout]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDescriptorSetLayout(device: u64, descriptor_set_layout: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_DESCRIPTOR_SET_LAYOUT, &[device, descriptor_set_layout, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDescriptorPool(device: u64, p_create_info: u64, p_allocator: u64, p_descriptor_pool: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_DESCRIPTOR_POOL, &[device, p_create_info, p_allocator, p_descriptor_pool]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDescriptorPool(device: u64, descriptor_pool: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_DESCRIPTOR_POOL, &[device, descriptor_pool, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetDescriptorPool(device: u64, descriptor_pool: u64, flags: u32) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::RESET_DESCRIPTOR_POOL, &[device, descriptor_pool, flags.into()]); 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkAllocateDescriptorSets(device: u64, p_allocate_info: u64, p_descriptor_sets: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::ALLOCATE_DESCRIPTOR_SETS, &[device, p_allocate_info, p_descriptor_sets]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkFreeDescriptorSets(device: u64, descriptor_pool: u64, descriptor_set_count: u32, p_descriptor_sets: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::FREE_DESCRIPTOR_SETS, &[device, descriptor_pool, descriptor_set_count.into(), p_descriptor_sets]); 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkUpdateDescriptorSets(device: u64, descriptor_write_count: u32, p_descriptor_writes: u64, descriptor_copy_count: u32, p_descriptor_copies: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::UPDATE_DESCRIPTOR_SETS, &[device, descriptor_write_count.into(), p_descriptor_writes, descriptor_copy_count.into(), p_descriptor_copies]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateFramebuffer(device: u64, p_create_info: u64, p_allocator: u64, p_framebuffer: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_FRAMEBUFFER, &[device, p_create_info, p_allocator, p_framebuffer]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyFramebuffer(device: u64, framebuffer: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_FRAMEBUFFER, &[device, framebuffer, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateRenderPass(device: u64, p_create_info: u64, p_allocator: u64, p_render_pass: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_RENDER_PASS, &[device, p_create_info, p_allocator, p_render_pass]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyRenderPass(device: u64, render_pass: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_RENDER_PASS, &[device, render_pass, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetRenderAreaGranularity(device: u64, render_pass: u64, p_granularity: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_RENDER_AREA_GRANULARITY, &[device, render_pass, p_granularity]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateCommandPool(device: u64, p_create_info: u64, p_allocator: u64, p_command_pool: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_COMMAND_POOL, &[device, p_create_info, p_allocator, p_command_pool]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetCommandPool(device: u64, command_pool: u64, flags: u32) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::RESET_COMMAND_POOL, &[device, command_pool, flags.into()]); 0 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindPipeline(command_buffer: u64, pipeline_bind_point: u32, pipeline: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_PIPELINE, &[command_buffer, pipeline_bind_point.into(), pipeline]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetViewport(command_buffer: u64, first_viewport: u32, viewport_count: u32, p_viewports: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_VIEWPORT, &[command_buffer, first_viewport.into(), viewport_count.into(), p_viewports]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetScissor(command_buffer: u64, first_scissor: u32, scissor_count: u32, p_scissors: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_SCISSOR, &[command_buffer, first_scissor.into(), scissor_count.into(), p_scissors]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLineWidth(command_buffer: u64, line_width: f32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LINE_WIDTH, &[command_buffer, line_width.to_bits().into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthBias(command_buffer: u64, depth_bias_constant_factor: f32, depth_bias_clamp: f32, depth_bias_slope_factor: f32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_BIAS, &[command_buffer, depth_bias_constant_factor.to_bits().into(), depth_bias_clamp.to_bits().into(), depth_bias_slope_factor.to_bits().into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetBlendConstants(command_buffer: u64, blend_constants: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_BLEND_CONSTANTS, &[command_buffer, blend_constants]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthBounds(command_buffer: u64, min_depth_bounds: f32, max_depth_bounds: f32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_BOUNDS, &[command_buffer, min_depth_bounds.to_bits().into(), max_depth_bounds.to_bits().into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetStencilCompareMask(command_buffer: u64, face_mask: u32, compare_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_STENCIL_COMPARE_MASK, &[command_buffer, face_mask.into(), compare_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetStencilWriteMask(command_buffer: u64, face_mask: u32, write_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_STENCIL_WRITE_MASK, &[command_buffer, face_mask.into(), write_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetStencilReference(command_buffer: u64, face_mask: u32, reference: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_STENCIL_REFERENCE, &[command_buffer, face_mask.into(), reference.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindDescriptorSets(command_buffer: u64, pipeline_bind_point: u32, layout: u64, first_set: u32, descriptor_set_count: u32, p_descriptor_sets: u64, dynamic_offset_count: u32, p_dynamic_offsets: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_DESCRIPTOR_SETS, &[command_buffer, pipeline_bind_point.into(), layout, first_set.into(), descriptor_set_count.into(), p_descriptor_sets, dynamic_offset_count.into(), p_dynamic_offsets]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindIndexBuffer(command_buffer: u64, buffer: u64, offset: u64, index_type: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_INDEX_BUFFER, &[command_buffer, buffer, offset, index_type.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindVertexBuffers(command_buffer: u64, first_binding: u32, binding_count: u32, p_buffers: u64, p_offsets: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_VERTEX_BUFFERS, &[command_buffer, first_binding.into(), binding_count.into(), p_buffers, p_offsets]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDraw(command_buffer: u64, vertex_count: u32, instance_count: u32, first_vertex: u32, first_instance: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW, &[command_buffer, vertex_count.into(), instance_count.into(), first_vertex.into(), first_instance.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndexed(command_buffer: u64, index_count: u32, instance_count: u32, first_index: u32, vertex_offset: i32, first_instance: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDEXED, &[command_buffer, index_count.into(), instance_count.into(), first_index.into(), vertex_offset as u64, first_instance.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndirect(command_buffer: u64, buffer: u64, offset: u64, draw_count: u32, stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDIRECT, &[command_buffer, buffer, offset, draw_count.into(), stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndexedIndirect(command_buffer: u64, buffer: u64, offset: u64, draw_count: u32, stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDEXED_INDIRECT, &[command_buffer, buffer, offset, draw_count.into(), stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDispatch(command_buffer: u64, group_count_x: u32, group_count_y: u32, group_count_z: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DISPATCH, &[command_buffer, group_count_x.into(), group_count_y.into(), group_count_z.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDispatchIndirect(command_buffer: u64, buffer: u64, offset: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DISPATCH_INDIRECT, &[command_buffer, buffer, offset]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyBuffer(command_buffer: u64, src_buffer: u64, dst_buffer: u64, region_count: u32, p_regions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_BUFFER, &[command_buffer, src_buffer, dst_buffer, region_count.into(), p_regions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyImage(command_buffer: u64, src_image: u64, src_image_layout: u32, dst_image: u64, dst_image_layout: u32, region_count: u32, p_regions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_IMAGE, &[command_buffer, src_image, src_image_layout.into(), dst_image, dst_image_layout.into(), region_count.into(), p_regions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBlitImage(command_buffer: u64, src_image: u64, src_image_layout: u32, dst_image: u64, dst_image_layout: u32, region_count: u32, p_regions: u64, filter: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BLIT_IMAGE, &[command_buffer, src_image, src_image_layout.into(), dst_image, dst_image_layout.into(), region_count.into(), p_regions, filter.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyBufferToImage(command_buffer: u64, src_buffer: u64, dst_image: u64, dst_image_layout: u32, region_count: u32, p_regions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_BUFFER_TO_IMAGE, &[command_buffer, src_buffer, dst_image, dst_image_layout.into(), region_count.into(), p_regions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyImageToBuffer(command_buffer: u64, src_image: u64, src_image_layout: u32, dst_buffer: u64, region_count: u32, p_regions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_IMAGE_TO_BUFFER, &[command_buffer, src_image, src_image_layout.into(), dst_buffer, region_count.into(), p_regions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdUpdateBuffer(command_buffer: u64, dst_buffer: u64, dst_offset: u64, data_size: u64, p_data: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_UPDATE_BUFFER, &[command_buffer, dst_buffer, dst_offset, data_size, p_data]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdFillBuffer(command_buffer: u64, dst_buffer: u64, dst_offset: u64, size: u64, data: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_FILL_BUFFER, &[command_buffer, dst_buffer, dst_offset, size, data.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdClearColorImage(command_buffer: u64, image: u64, image_layout: u32, p_color: u64, range_count: u32, p_ranges: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_CLEAR_COLOR_IMAGE, &[command_buffer, image, image_layout.into(), p_color, range_count.into(), p_ranges]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdClearDepthStencilImage(command_buffer: u64, image: u64, image_layout: u32, p_depth_stencil: u64, range_count: u32, p_ranges: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_CLEAR_DEPTH_STENCIL_IMAGE, &[command_buffer, image, image_layout.into(), p_depth_stencil, range_count.into(), p_ranges]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdClearAttachments(command_buffer: u64, attachment_count: u32, p_attachments: u64, rect_count: u32, p_rects: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_CLEAR_ATTACHMENTS, &[command_buffer, attachment_count.into(), p_attachments, rect_count.into(), p_rects]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdResolveImage(command_buffer: u64, src_image: u64, src_image_layout: u32, dst_image: u64, dst_image_layout: u32, region_count: u32, p_regions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_RESOLVE_IMAGE, &[command_buffer, src_image, src_image_layout.into(), dst_image, dst_image_layout.into(), region_count.into(), p_regions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetEvent(command_buffer: u64, event: u64, stage_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_EVENT, &[command_buffer, event, stage_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdResetEvent(command_buffer: u64, event: u64, stage_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_RESET_EVENT, &[command_buffer, event, stage_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdWaitEvents(command_buffer: u64, event_count: u32, p_events: u64, src_stage_mask: u32, dst_stage_mask: u32, memory_barrier_count: u32, p_memory_barriers: u64, buffer_memory_barrier_count: u32, p_buffer_memory_barriers: u64, image_memory_barrier_count: u32, p_image_memory_barriers: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_WAIT_EVENTS, &[command_buffer, event_count.into(), p_events, src_stage_mask.into(), dst_stage_mask.into(), memory_barrier_count.into(), p_memory_barriers, buffer_memory_barrier_count.into(), p_buffer_memory_barriers, image_memory_barrier_count.into(), p_image_memory_barriers]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPipelineBarrier(command_buffer: u64, src_stage_mask: u32, dst_stage_mask: u32, dependency_flags: u32, memory_barrier_count: u32, p_memory_barriers: u64, buffer_memory_barrier_count: u32, p_buffer_memory_barriers: u64, image_memory_barrier_count: u32, p_image_memory_barriers: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PIPELINE_BARRIER, &[command_buffer, src_stage_mask.into(), dst_stage_mask.into(), dependency_flags.into(), memory_barrier_count.into(), p_memory_barriers, buffer_memory_barrier_count.into(), p_buffer_memory_barriers, image_memory_barrier_count.into(), p_image_memory_barriers]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginQuery(command_buffer: u64, query_pool: u64, query: u32, flags: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_QUERY, &[command_buffer, query_pool, query.into(), flags.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndQuery(command_buffer: u64, query_pool: u64, query: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_QUERY, &[command_buffer, query_pool, query.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdResetQueryPool(command_buffer: u64, query_pool: u64, first_query: u32, query_count: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_RESET_QUERY_POOL, &[command_buffer, query_pool, first_query.into(), query_count.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdWriteTimestamp(command_buffer: u64, pipeline_stage: u32, query_pool: u64, query: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_WRITE_TIMESTAMP, &[command_buffer, pipeline_stage.into(), query_pool, query.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyQueryPoolResults(command_buffer: u64, query_pool: u64, first_query: u32, query_count: u32, dst_buffer: u64, dst_offset: u64, stride: u64, flags: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_QUERY_POOL_RESULTS, &[command_buffer, query_pool, first_query.into(), query_count.into(), dst_buffer, dst_offset, stride, flags.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushConstants(command_buffer: u64, layout: u64, stage_flags: u32, offset: u32, size: u32, p_values: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PUSH_CONSTANTS, &[command_buffer, layout, stage_flags.into(), offset.into(), size.into(), p_values]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginRenderPass(command_buffer: u64, p_render_pass_begin: u64, contents: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_RENDER_PASS, &[command_buffer, p_render_pass_begin, contents.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdNextSubpass(command_buffer: u64, contents: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_NEXT_SUBPASS, &[command_buffer, contents.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndRenderPass(command_buffer: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_RENDER_PASS, &[command_buffer]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdExecuteCommands(command_buffer: u64, command_buffer_count: u32, p_command_buffers: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_EXECUTE_COMMANDS, &[command_buffer, command_buffer_count.into(), p_command_buffers]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindBufferMemory2(device: u64, bind_info_count: u32, p_bind_infos: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::BIND_BUFFER_MEMORY2, &[device, bind_info_count.into(), p_bind_infos]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkBindImageMemory2(device: u64, bind_info_count: u32, p_bind_infos: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::BIND_IMAGE_MEMORY2, &[device, bind_info_count.into(), p_bind_infos]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceGroupPeerMemoryFeatures(device: u64, heap_index: u32, local_device_index: u32, remote_device_index: u32, p_peer_memory_features: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_GROUP_PEER_MEMORY_FEATURES, &[device, heap_index.into(), local_device_index.into(), remote_device_index.into(), p_peer_memory_features]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDeviceMask(command_buffer: u64, device_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEVICE_MASK, &[command_buffer, device_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDispatchBase(command_buffer: u64, base_group_x: u32, base_group_y: u32, base_group_z: u32, group_count_x: u32, group_count_y: u32, group_count_z: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DISPATCH_BASE, &[command_buffer, base_group_x.into(), base_group_y.into(), base_group_z.into(), group_count_x.into(), group_count_y.into(), group_count_z.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageMemoryRequirements2(device: u64, p_info: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_MEMORY_REQUIREMENTS2, &[device, p_info, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetBufferMemoryRequirements2(device: u64, p_info: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_BUFFER_MEMORY_REQUIREMENTS2, &[device, p_info, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageSparseMemoryRequirements2(device: u64, p_info: u64, p_sparse_memory_requirement_count: u64, p_sparse_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_SPARSE_MEMORY_REQUIREMENTS2, &[device, p_info, p_sparse_memory_requirement_count, p_sparse_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceProperties2(physical_device: u64, p_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_PROPERTIES2, &[physical_device, p_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFormatProperties2(physical_device: u64, format: u32, p_format_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_FORMAT_PROPERTIES2, &[physical_device, format.into(), p_format_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceImageFormatProperties2(physical_device: u64, p_image_format_info: u64, p_image_format_properties: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PHYSICAL_DEVICE_IMAGE_FORMAT_PROPERTIES2, &[physical_device, p_image_format_info, p_image_format_properties]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceQueueFamilyProperties2(physical_device: u64, p_queue_family_property_count: u64, p_queue_family_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_QUEUE_FAMILY_PROPERTIES2, &[physical_device, p_queue_family_property_count, p_queue_family_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceSparseImageFormatProperties2(physical_device: u64, p_format_info: u64, p_property_count: u64, p_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_SPARSE_IMAGE_FORMAT_PROPERTIES2, &[physical_device, p_format_info, p_property_count, p_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkTrimCommandPool(device: u64, command_pool: u64, flags: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::TRIM_COMMAND_POOL, &[device, command_pool, flags.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateSamplerYcbcrConversion(device: u64, p_create_info: u64, p_allocator: u64, p_ycbcr_conversion: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_SAMPLER_YCBCR_CONVERSION, &[device, p_create_info, p_allocator, p_ycbcr_conversion]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroySamplerYcbcrConversion(device: u64, ycbcr_conversion: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_SAMPLER_YCBCR_CONVERSION, &[device, ycbcr_conversion, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceExternalBufferProperties(physical_device: u64, p_external_buffer_info: u64, p_external_buffer_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_EXTERNAL_BUFFER_PROPERTIES, &[physical_device, p_external_buffer_info, p_external_buffer_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceExternalFenceProperties(physical_device: u64, p_external_fence_info: u64, p_external_fence_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_EXTERNAL_FENCE_PROPERTIES, &[physical_device, p_external_fence_info, p_external_fence_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceExternalSemaphoreProperties(physical_device: u64, p_external_semaphore_info: u64, p_external_semaphore_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_EXTERNAL_SEMAPHORE_PROPERTIES, &[physical_device, p_external_semaphore_info, p_external_semaphore_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDescriptorSetLayoutSupport(device: u64, p_create_info: u64, p_support: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DESCRIPTOR_SET_LAYOUT_SUPPORT, &[device, p_create_info, p_support]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndirectCount(command_buffer: u64, buffer: u64, offset: u64, count_buffer: u64, count_buffer_offset: u64, max_draw_count: u32, stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDIRECT_COUNT, &[command_buffer, buffer, offset, count_buffer, count_buffer_offset, max_draw_count.into(), stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndexedIndirectCount(command_buffer: u64, buffer: u64, offset: u64, count_buffer: u64, count_buffer_offset: u64, max_draw_count: u32, stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDEXED_INDIRECT_COUNT, &[command_buffer, buffer, offset, count_buffer, count_buffer_offset, max_draw_count.into(), stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateRenderPass2(device: u64, p_create_info: u64, p_allocator: u64, p_render_pass: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_RENDER_PASS2, &[device, p_create_info, p_allocator, p_render_pass]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginRenderPass2(command_buffer: u64, p_render_pass_begin: u64, p_subpass_begin_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_RENDER_PASS2, &[command_buffer, p_render_pass_begin, p_subpass_begin_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdNextSubpass2(command_buffer: u64, p_subpass_begin_info: u64, p_subpass_end_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_NEXT_SUBPASS2, &[command_buffer, p_subpass_begin_info, p_subpass_end_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndRenderPass2(command_buffer: u64, p_subpass_end_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_RENDER_PASS2, &[command_buffer, p_subpass_end_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkResetQueryPool(device: u64, query_pool: u64, first_query: u32, query_count: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::RESET_QUERY_POOL, &[device, query_pool, first_query.into(), query_count.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetSemaphoreCounterValue(device: u64, semaphore: u64, p_value: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_SEMAPHORE_COUNTER_VALUE, &[device, semaphore, p_value]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkSignalSemaphore(device: u64, p_signal_info: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::SIGNAL_SEMAPHORE, &[device, p_signal_info]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetBufferDeviceAddress(device: u64, p_info: u64) -> u64 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_BUFFER_DEVICE_ADDRESS, &[device, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetBufferOpaqueCaptureAddress(device: u64, p_info: u64) -> u64 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_BUFFER_OPAQUE_CAPTURE_ADDRESS, &[device, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceMemoryOpaqueCaptureAddress(device: u64, p_info: u64) -> u64 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_DEVICE_MEMORY_OPAQUE_CAPTURE_ADDRESS, &[device, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindTransformFeedbackBuffersEXT(command_buffer: u64, first_binding: u32, binding_count: u32, p_buffers: u64, p_offsets: u64, p_sizes: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_TRANSFORM_FEEDBACK_BUFFERS_EXT, &[command_buffer, first_binding.into(), binding_count.into(), p_buffers, p_offsets, p_sizes]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginTransformFeedbackEXT(command_buffer: u64, first_counter_buffer: u32, counter_buffer_count: u32, p_counter_buffers: u64, p_counter_buffer_offsets: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_TRANSFORM_FEEDBACK_EXT, &[command_buffer, first_counter_buffer.into(), counter_buffer_count.into(), p_counter_buffers, p_counter_buffer_offsets]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndTransformFeedbackEXT(command_buffer: u64, first_counter_buffer: u32, counter_buffer_count: u32, p_counter_buffers: u64, p_counter_buffer_offsets: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_TRANSFORM_FEEDBACK_EXT, &[command_buffer, first_counter_buffer.into(), counter_buffer_count.into(), p_counter_buffers, p_counter_buffer_offsets]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginQueryIndexedEXT(command_buffer: u64, query_pool: u64, query: u32, flags: u32, index: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_QUERY_INDEXED_EXT, &[command_buffer, query_pool, query.into(), flags.into(), index.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndQueryIndexedEXT(command_buffer: u64, query_pool: u64, query: u32, index: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_QUERY_INDEXED_EXT, &[command_buffer, query_pool, query.into(), index.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawIndirectByteCountEXT(command_buffer: u64, instance_count: u32, first_instance: u32, counter_buffer: u64, counter_buffer_offset: u64, counter_offset: u32, vertex_stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_INDIRECT_BYTE_COUNT_EXT, &[command_buffer, instance_count.into(), first_instance.into(), counter_buffer, counter_buffer_offset, counter_offset.into(), vertex_stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageDrmFormatModifierPropertiesEXT(device: u64, image: u64, p_properties: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_IMAGE_DRM_FORMAT_MODIFIER_PROPERTIES_EXT, &[device, image, p_properties]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceToolProperties(physical_device: u64, p_tool_count: u64, p_tool_properties: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PHYSICAL_DEVICE_TOOL_PROPERTIES, &[physical_device, p_tool_count, p_tool_properties]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetEvent2(command_buffer: u64, event: u64, p_dependency_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_EVENT2, &[command_buffer, event, p_dependency_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdResetEvent2(command_buffer: u64, event: u64, stage_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_RESET_EVENT2, &[command_buffer, event, stage_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdWaitEvents2(command_buffer: u64, event_count: u32, p_events: u64, p_dependency_infos: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_WAIT_EVENTS2, &[command_buffer, event_count.into(), p_events, p_dependency_infos]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPipelineBarrier2(command_buffer: u64, p_dependency_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PIPELINE_BARRIER2, &[command_buffer, p_dependency_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdWriteTimestamp2(command_buffer: u64, stage: u32, query_pool: u64, query: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_WRITE_TIMESTAMP2, &[command_buffer, stage.into(), query_pool, query.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkQueueSubmit2(queue: u64, submit_count: u32, p_submits: u64, fence: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::QUEUE_SUBMIT2, &[queue, submit_count.into(), p_submits, fence]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyBuffer2(command_buffer: u64, p_copy_buffer_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_BUFFER2, &[command_buffer, p_copy_buffer_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyImage2(command_buffer: u64, p_copy_image_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_IMAGE2, &[command_buffer, p_copy_image_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyBufferToImage2(command_buffer: u64, p_copy_buffer_to_image_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_BUFFER_TO_IMAGE2, &[command_buffer, p_copy_buffer_to_image_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyImageToBuffer2(command_buffer: u64, p_copy_image_to_buffer_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_IMAGE_TO_BUFFER2, &[command_buffer, p_copy_image_to_buffer_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBlitImage2(command_buffer: u64, p_blit_image_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BLIT_IMAGE2, &[command_buffer, p_blit_image_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdResolveImage2(command_buffer: u64, p_resolve_image_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_RESOLVE_IMAGE2, &[command_buffer, p_resolve_image_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginRendering(command_buffer: u64, p_rendering_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_RENDERING, &[command_buffer, p_rendering_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndRendering(command_buffer: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_RENDERING, &[command_buffer]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetCullMode(command_buffer: u64, cull_mode: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_CULL_MODE, &[command_buffer, cull_mode.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetFrontFace(command_buffer: u64, front_face: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_FRONT_FACE, &[command_buffer, front_face.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetPrimitiveTopology(command_buffer: u64, primitive_topology: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_PRIMITIVE_TOPOLOGY, &[command_buffer, primitive_topology.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetViewportWithCount(command_buffer: u64, viewport_count: u32, p_viewports: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_VIEWPORT_WITH_COUNT, &[command_buffer, viewport_count.into(), p_viewports]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetScissorWithCount(command_buffer: u64, scissor_count: u32, p_scissors: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_SCISSOR_WITH_COUNT, &[command_buffer, scissor_count.into(), p_scissors]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindVertexBuffers2(command_buffer: u64, first_binding: u32, binding_count: u32, p_buffers: u64, p_offsets: u64, p_sizes: u64, p_strides: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_VERTEX_BUFFERS2, &[command_buffer, first_binding.into(), binding_count.into(), p_buffers, p_offsets, p_sizes, p_strides]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthTestEnable(command_buffer: u64, depth_test_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_TEST_ENABLE, &[command_buffer, depth_test_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthWriteEnable(command_buffer: u64, depth_write_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_WRITE_ENABLE, &[command_buffer, depth_write_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthCompareOp(command_buffer: u64, depth_compare_op: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_COMPARE_OP, &[command_buffer, depth_compare_op.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthBoundsTestEnable(command_buffer: u64, depth_bounds_test_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_BOUNDS_TEST_ENABLE, &[command_buffer, depth_bounds_test_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetStencilTestEnable(command_buffer: u64, stencil_test_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_STENCIL_TEST_ENABLE, &[command_buffer, stencil_test_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetStencilOp(command_buffer: u64, face_mask: u32, fail_op: u32, pass_op: u32, depth_fail_op: u32, compare_op: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_STENCIL_OP, &[command_buffer, face_mask.into(), fail_op.into(), pass_op.into(), depth_fail_op.into(), compare_op.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRasterizerDiscardEnable(command_buffer: u64, rasterizer_discard_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RASTERIZER_DISCARD_ENABLE, &[command_buffer, rasterizer_discard_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthBiasEnable(command_buffer: u64, depth_bias_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_BIAS_ENABLE, &[command_buffer, depth_bias_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetPrimitiveRestartEnable(command_buffer: u64, primitive_restart_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_PRIMITIVE_RESTART_ENABLE, &[command_buffer, primitive_restart_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceBufferMemoryRequirements(device: u64, p_info: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_BUFFER_MEMORY_REQUIREMENTS, &[device, p_info, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceImageMemoryRequirements(device: u64, p_info: u64, p_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_IMAGE_MEMORY_REQUIREMENTS, &[device, p_info, p_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceImageSparseMemoryRequirements(device: u64, p_info: u64, p_sparse_memory_requirement_count: u64, p_sparse_memory_requirements: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_IMAGE_SPARSE_MEMORY_REQUIREMENTS, &[device, p_info, p_sparse_memory_requirement_count, p_sparse_memory_requirements]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetPatchControlPointsEXT(command_buffer: u64, patch_control_points: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_PATCH_CONTROL_POINTS_EXT, &[command_buffer, patch_control_points.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLogicOpEXT(command_buffer: u64, logic_op: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LOGIC_OP_EXT, &[command_buffer, logic_op.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceCalibrateableTimeDomainsKHR(physical_device: u64, p_time_domain_count: u64, p_time_domains: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PHYSICAL_DEVICE_CALIBRATEABLE_TIME_DOMAINS_KHR, &[physical_device, p_time_domain_count, p_time_domains]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetCalibratedTimestampsKHR(device: u64, timestamp_count: u32, p_timestamp_infos: u64, p_timestamps: u64, p_max_deviation: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_CALIBRATED_TIMESTAMPS_KHR, &[device, timestamp_count.into(), p_timestamp_infos, p_timestamps, p_max_deviation]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLineStipple(command_buffer: u64, line_stipple_factor: u32, line_stipple_pattern: u16) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LINE_STIPPLE, &[command_buffer, line_stipple_factor.into(), line_stipple_pattern.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBeginConditionalRenderingEXT(command_buffer: u64, p_conditional_rendering_begin: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BEGIN_CONDITIONAL_RENDERING_EXT, &[command_buffer, p_conditional_rendering_begin]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdEndConditionalRenderingEXT(command_buffer: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_END_CONDITIONAL_RENDERING_EXT, &[command_buffer]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawMultiEXT(command_buffer: u64, draw_count: u32, p_vertex_info: u64, instance_count: u32, first_instance: u32, stride: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_MULTI_EXT, &[command_buffer, draw_count.into(), p_vertex_info, instance_count.into(), first_instance.into(), stride.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdDrawMultiIndexedEXT(command_buffer: u64, draw_count: u32, p_index_info: u64, instance_count: u32, first_instance: u32, stride: u32, p_vertex_offset: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_DRAW_MULTI_INDEXED_EXT, &[command_buffer, draw_count.into(), p_index_info, instance_count.into(), first_instance.into(), stride.into(), p_vertex_offset]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushDescriptorSet(command_buffer: u64, pipeline_bind_point: u32, layout: u64, set: u32, descriptor_write_count: u32, p_descriptor_writes: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PUSH_DESCRIPTOR_SET, &[command_buffer, pipeline_bind_point.into(), layout, set.into(), descriptor_write_count.into(), p_descriptor_writes]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetColorWriteEnableEXT(command_buffer: u64, attachment_count: u32, p_color_write_enables: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_COLOR_WRITE_ENABLE_EXT, &[command_buffer, attachment_count.into(), p_color_write_enables]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetVertexInputEXT(command_buffer: u64, vertex_binding_description_count: u32, p_vertex_binding_descriptions: u64, vertex_attribute_description_count: u32, p_vertex_attribute_descriptions: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_VERTEX_INPUT_EXT, &[command_buffer, vertex_binding_description_count.into(), p_vertex_binding_descriptions, vertex_attribute_description_count.into(), p_vertex_attribute_descriptions]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetTessellationDomainOriginEXT(command_buffer: u64, domain_origin: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_TESSELLATION_DOMAIN_ORIGIN_EXT, &[command_buffer, domain_origin.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthClampEnableEXT(command_buffer: u64, depth_clamp_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_CLAMP_ENABLE_EXT, &[command_buffer, depth_clamp_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetPolygonModeEXT(command_buffer: u64, polygon_mode: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_POLYGON_MODE_EXT, &[command_buffer, polygon_mode.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRasterizationSamplesEXT(command_buffer: u64, rasterization_samples: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RASTERIZATION_SAMPLES_EXT, &[command_buffer, rasterization_samples.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetSampleMaskEXT(command_buffer: u64, samples: u32, p_sample_mask: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_SAMPLE_MASK_EXT, &[command_buffer, samples.into(), p_sample_mask]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetAlphaToCoverageEnableEXT(command_buffer: u64, alpha_to_coverage_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_ALPHA_TO_COVERAGE_ENABLE_EXT, &[command_buffer, alpha_to_coverage_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetAlphaToOneEnableEXT(command_buffer: u64, alpha_to_one_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_ALPHA_TO_ONE_ENABLE_EXT, &[command_buffer, alpha_to_one_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLogicOpEnableEXT(command_buffer: u64, logic_op_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LOGIC_OP_ENABLE_EXT, &[command_buffer, logic_op_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetColorBlendEnableEXT(command_buffer: u64, first_attachment: u32, attachment_count: u32, p_color_blend_enables: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_COLOR_BLEND_ENABLE_EXT, &[command_buffer, first_attachment.into(), attachment_count.into(), p_color_blend_enables]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetColorBlendEquationEXT(command_buffer: u64, first_attachment: u32, attachment_count: u32, p_color_blend_equations: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_COLOR_BLEND_EQUATION_EXT, &[command_buffer, first_attachment.into(), attachment_count.into(), p_color_blend_equations]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetColorWriteMaskEXT(command_buffer: u64, first_attachment: u32, attachment_count: u32, p_color_write_masks: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_COLOR_WRITE_MASK_EXT, &[command_buffer, first_attachment.into(), attachment_count.into(), p_color_write_masks]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRasterizationStreamEXT(command_buffer: u64, rasterization_stream: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RASTERIZATION_STREAM_EXT, &[command_buffer, rasterization_stream.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetConservativeRasterizationModeEXT(command_buffer: u64, conservative_rasterization_mode: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_CONSERVATIVE_RASTERIZATION_MODE_EXT, &[command_buffer, conservative_rasterization_mode.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetExtraPrimitiveOverestimationSizeEXT(command_buffer: u64, extra_primitive_overestimation_size: f32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_EXTRA_PRIMITIVE_OVERESTIMATION_SIZE_EXT, &[command_buffer, extra_primitive_overestimation_size.to_bits().into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthClipEnableEXT(command_buffer: u64, depth_clip_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_CLIP_ENABLE_EXT, &[command_buffer, depth_clip_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetSampleLocationsEnableEXT(command_buffer: u64, sample_locations_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_SAMPLE_LOCATIONS_ENABLE_EXT, &[command_buffer, sample_locations_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetColorBlendAdvancedEXT(command_buffer: u64, first_attachment: u32, attachment_count: u32, p_color_blend_advanced: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_COLOR_BLEND_ADVANCED_EXT, &[command_buffer, first_attachment.into(), attachment_count.into(), p_color_blend_advanced]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetProvokingVertexModeEXT(command_buffer: u64, provoking_vertex_mode: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_PROVOKING_VERTEX_MODE_EXT, &[command_buffer, provoking_vertex_mode.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLineRasterizationModeEXT(command_buffer: u64, line_rasterization_mode: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LINE_RASTERIZATION_MODE_EXT, &[command_buffer, line_rasterization_mode.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetLineStippleEnableEXT(command_buffer: u64, stippled_line_enable: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_LINE_STIPPLE_ENABLE_EXT, &[command_buffer, stippled_line_enable.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthClipNegativeOneToOneEXT(command_buffer: u64, negative_one_to_one: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_CLIP_NEGATIVE_ONE_TO_ONE_EXT, &[command_buffer, negative_one_to_one.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceFragmentShadingRatesKHR(physical_device: u64, p_fragment_shading_rate_count: u64, p_fragment_shading_rates: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_PHYSICAL_DEVICE_FRAGMENT_SHADING_RATES_KHR, &[physical_device, p_fragment_shading_rate_count, p_fragment_shading_rates]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetFragmentShadingRateKHR(command_buffer: u64, p_fragment_size: u64, combiner_ops: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_FRAGMENT_SHADING_RATE_KHR, &[command_buffer, p_fragment_size, combiner_ops]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindIndexBuffer2(command_buffer: u64, buffer: u64, offset: u64, size: u64, index_type: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_INDEX_BUFFER2, &[command_buffer, buffer, offset, size, index_type.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetRenderingAreaGranularity(device: u64, p_rendering_area_info: u64, p_granularity: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_RENDERING_AREA_GRANULARITY, &[device, p_rendering_area_info, p_granularity]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceImageSubresourceLayout(device: u64, p_info: u64, p_layout: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_IMAGE_SUBRESOURCE_LAYOUT, &[device, p_info, p_layout]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetImageSubresourceLayout2(device: u64, image: u64, p_subresource: u64, p_layout: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_IMAGE_SUBRESOURCE_LAYOUT2, &[device, image, p_subresource, p_layout]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetSampleLocationsEXT(command_buffer: u64, p_sample_locations_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_SAMPLE_LOCATIONS_EXT, &[command_buffer, p_sample_locations_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetPhysicalDeviceMultisamplePropertiesEXT(physical_device: u64, samples: u32, p_multisample_properties: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_PHYSICAL_DEVICE_MULTISAMPLE_PROPERTIES_EXT, &[physical_device, samples.into(), p_multisample_properties]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRenderingAttachmentLocations(command_buffer: u64, p_location_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RENDERING_ATTACHMENT_LOCATIONS, &[command_buffer, p_location_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRenderingInputAttachmentIndices(command_buffer: u64, p_input_attachment_index_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RENDERING_INPUT_ATTACHMENT_INDICES, &[command_buffer, p_input_attachment_index_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdBindDescriptorSets2(command_buffer: u64, p_bind_descriptor_sets_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_BIND_DESCRIPTOR_SETS2, &[command_buffer, p_bind_descriptor_sets_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushConstants2(command_buffer: u64, p_push_constants_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PUSH_CONSTANTS2, &[command_buffer, p_push_constants_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdPushDescriptorSet2(command_buffer: u64, p_push_descriptor_set_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_PUSH_DESCRIPTOR_SET2, &[command_buffer, p_push_descriptor_set_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCopyImageToImage(device: u64, p_copy_image_to_image_info: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::COPY_IMAGE_TO_IMAGE, &[device, p_copy_image_to_image_info]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkTransitionImageLayout(device: u64, transition_count: u32, p_transitions: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::TRANSITION_IMAGE_LAYOUT, &[device, transition_count.into(), p_transitions]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateDeferredOperationKHR(device: u64, p_allocator: u64, p_deferred_operation: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_DEFERRED_OPERATION_KHR, &[device, p_allocator, p_deferred_operation]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyDeferredOperationKHR(device: u64, operation: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_DEFERRED_OPERATION_KHR, &[device, operation, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeferredOperationMaxConcurrencyKHR(device: u64, operation: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_DEFERRED_OPERATION_MAX_CONCURRENCY_KHR, &[device, operation]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeferredOperationResultKHR(device: u64, operation: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_DEFERRED_OPERATION_RESULT_KHR, &[device, operation]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDeferredOperationJoinKHR(device: u64, operation: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::DEFERRED_OPERATION_JOIN_KHR, &[device, operation]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateAccelerationStructureKHR(device: u64, p_create_info: u64, p_allocator: u64, p_acceleration_structure: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_ACCELERATION_STRUCTURE_KHR, &[device, p_create_info, p_allocator, p_acceleration_structure]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkDestroyAccelerationStructureKHR(device: u64, acceleration_structure: u64, p_allocator: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { send(&table::DESTROY_ACCELERATION_STRUCTURE_KHR, &[device, acceleration_structure, p_allocator]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCopyAccelerationStructureKHR(device: u64, deferred_operation: u64, p_info: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::COPY_ACCELERATION_STRUCTURE_KHR, &[device, deferred_operation, p_info]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkWriteAccelerationStructuresPropertiesKHR(device: u64, acceleration_structure_count: u32, p_acceleration_structures: u64, query_type: u32, data_size: u64, p_data: u64, stride: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::WRITE_ACCELERATION_STRUCTURES_PROPERTIES_KHR, &[device, acceleration_structure_count.into(), p_acceleration_structures, query_type.into(), data_size, p_data, stride]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyAccelerationStructureKHR(command_buffer: u64, p_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_ACCELERATION_STRUCTURE_KHR, &[command_buffer, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyAccelerationStructureToMemoryKHR(command_buffer: u64, p_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_ACCELERATION_STRUCTURE_TO_MEMORY_KHR, &[command_buffer, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdCopyMemoryToAccelerationStructureKHR(command_buffer: u64, p_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_COPY_MEMORY_TO_ACCELERATION_STRUCTURE_KHR, &[command_buffer, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetAccelerationStructureDeviceAddressKHR(device: u64, p_info: u64) -> u64 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_ACCELERATION_STRUCTURE_DEVICE_ADDRESS_KHR, &[device, p_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdWriteAccelerationStructuresPropertiesKHR(command_buffer: u64, acceleration_structure_count: u32, p_acceleration_structures: u64, query_type: u32, query_pool: u64, first_query: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_WRITE_ACCELERATION_STRUCTURES_PROPERTIES_KHR, &[command_buffer, acceleration_structure_count.into(), p_acceleration_structures, query_type.into(), query_pool, first_query.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetDeviceAccelerationStructureCompatibilityKHR(device: u64, p_version_info: u64, p_compatibility: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { { _ = ask(&table::GET_DEVICE_ACCELERATION_STRUCTURE_COMPATIBILITY_KHR, &[device, p_version_info, p_compatibility]); } }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdTraceRaysKHR(command_buffer: u64, p_raygen_shader_binding_table: u64, p_miss_shader_binding_table: u64, p_hit_shader_binding_table: u64, p_callable_shader_binding_table: u64, width: u32, height: u32, depth: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_TRACE_RAYS_KHR, &[command_buffer, p_raygen_shader_binding_table, p_miss_shader_binding_table, p_hit_shader_binding_table, p_callable_shader_binding_table, width.into(), height.into(), depth.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCreateRayTracingPipelinesKHR(device: u64, deferred_operation: u64, pipeline_cache: u64, create_info_count: u32, p_create_infos: u64, p_allocator: u64, p_pipelines: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::CREATE_RAY_TRACING_PIPELINES_KHR, &[device, deferred_operation, pipeline_cache, create_info_count.into(), p_create_infos, p_allocator, p_pipelines]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetRayTracingShaderGroupHandlesKHR(device: u64, pipeline: u64, first_group: u32, group_count: u32, data_size: u64, p_data: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_RAY_TRACING_SHADER_GROUP_HANDLES_KHR, &[device, pipeline, first_group.into(), group_count.into(), data_size, p_data]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetRayTracingCaptureReplayShaderGroupHandlesKHR(device: u64, pipeline: u64, first_group: u32, group_count: u32, data_size: u64, p_data: u64) -> i32 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_RAY_TRACING_CAPTURE_REPLAY_SHADER_GROUP_HANDLES_KHR, &[device, pipeline, first_group.into(), group_count.into(), data_size, p_data]) as i32 }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdTraceRaysIndirectKHR(command_buffer: u64, p_raygen_shader_binding_table: u64, p_miss_shader_binding_table: u64, p_hit_shader_binding_table: u64, p_callable_shader_binding_table: u64, indirect_device_address: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_TRACE_RAYS_INDIRECT_KHR, &[command_buffer, p_raygen_shader_binding_table, p_miss_shader_binding_table, p_hit_shader_binding_table, p_callable_shader_binding_table, indirect_device_address]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkGetRayTracingShaderGroupStackSizeKHR(device: u64, pipeline: u64, group: u32, group_shader: u32) -> u64 {
    // SAFETY: contrato do Vulkan.
    unsafe { ask(&table::GET_RAY_TRACING_SHADER_GROUP_STACK_SIZE_KHR, &[device, pipeline, group.into(), group_shader.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetRayTracingPipelineStackSizeKHR(command_buffer: u64, pipeline_stack_size: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_RAY_TRACING_PIPELINE_STACK_SIZE_KHR, &[command_buffer, pipeline_stack_size.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdTraceRaysIndirect2KHR(command_buffer: u64, indirect_device_address: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_TRACE_RAYS_INDIRECT2_KHR, &[command_buffer, indirect_device_address]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthBias2EXT(command_buffer: u64, p_depth_bias_info: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_BIAS2_EXT, &[command_buffer, p_depth_bias_info]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetAttachmentFeedbackLoopEnableEXT(command_buffer: u64, aspect_mask: u32) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_ATTACHMENT_FEEDBACK_LOOP_ENABLE_EXT, &[command_buffer, aspect_mask.into()]) }
}
#[unsafe(no_mangle)]
pub unsafe extern "system" fn vkCmdSetDepthClampRangeEXT(command_buffer: u64, depth_clamp_mode: u32, p_depth_clamp_range: u64) {
    // SAFETY: contrato do Vulkan.
    unsafe { record(&table::CMD_SET_DEPTH_CLAMP_RANGE_EXT, &[command_buffer, depth_clamp_mode.into(), p_depth_clamp_range]) }
}

/// Todas as funções, em ordem alfabética, com os nomes alternativos.
pub static NAMES: &[(&str, crate::Function)] = &[
    ("vkAcquireNextImage2KHR", crate::Function(crate::present::vkAcquireNextImage2KHR as *const ())),
    ("vkAcquireNextImageKHR", crate::Function(crate::present::vkAcquireNextImageKHR as *const ())),
    ("vkAllocateCommandBuffers", crate::Function(crate::record::vkAllocateCommandBuffers as *const ())),
    ("vkAllocateDescriptorSets", crate::Function(vkAllocateDescriptorSets as *const ())),
    ("vkAllocateMemory", crate::Function(crate::memory::vkAllocateMemory as *const ())),
    ("vkBeginCommandBuffer", crate::Function(crate::record::vkBeginCommandBuffer as *const ())),
    ("vkBindBufferMemory", crate::Function(vkBindBufferMemory as *const ())),
    ("vkBindBufferMemory2", crate::Function(vkBindBufferMemory2 as *const ())),
    ("vkBindBufferMemory2KHR", crate::Function(vkBindBufferMemory2 as *const ())),
    ("vkBindImageMemory", crate::Function(vkBindImageMemory as *const ())),
    ("vkBindImageMemory2", crate::Function(vkBindImageMemory2 as *const ())),
    ("vkBindImageMemory2KHR", crate::Function(vkBindImageMemory2 as *const ())),
    ("vkCmdBeginConditionalRenderingEXT", crate::Function(vkCmdBeginConditionalRenderingEXT as *const ())),
    ("vkCmdBeginQuery", crate::Function(vkCmdBeginQuery as *const ())),
    ("vkCmdBeginQueryIndexedEXT", crate::Function(vkCmdBeginQueryIndexedEXT as *const ())),
    ("vkCmdBeginRenderPass", crate::Function(vkCmdBeginRenderPass as *const ())),
    ("vkCmdBeginRenderPass2", crate::Function(vkCmdBeginRenderPass2 as *const ())),
    ("vkCmdBeginRenderPass2KHR", crate::Function(vkCmdBeginRenderPass2 as *const ())),
    ("vkCmdBeginRendering", crate::Function(vkCmdBeginRendering as *const ())),
    ("vkCmdBeginRenderingKHR", crate::Function(vkCmdBeginRendering as *const ())),
    ("vkCmdBeginTransformFeedbackEXT", crate::Function(vkCmdBeginTransformFeedbackEXT as *const ())),
    ("vkCmdBindDescriptorSets", crate::Function(vkCmdBindDescriptorSets as *const ())),
    ("vkCmdBindDescriptorSets2", crate::Function(vkCmdBindDescriptorSets2 as *const ())),
    ("vkCmdBindDescriptorSets2KHR", crate::Function(vkCmdBindDescriptorSets2 as *const ())),
    ("vkCmdBindIndexBuffer", crate::Function(vkCmdBindIndexBuffer as *const ())),
    ("vkCmdBindIndexBuffer2", crate::Function(vkCmdBindIndexBuffer2 as *const ())),
    ("vkCmdBindIndexBuffer2KHR", crate::Function(vkCmdBindIndexBuffer2 as *const ())),
    ("vkCmdBindPipeline", crate::Function(vkCmdBindPipeline as *const ())),
    ("vkCmdBindTransformFeedbackBuffersEXT", crate::Function(vkCmdBindTransformFeedbackBuffersEXT as *const ())),
    ("vkCmdBindVertexBuffers", crate::Function(vkCmdBindVertexBuffers as *const ())),
    ("vkCmdBindVertexBuffers2", crate::Function(vkCmdBindVertexBuffers2 as *const ())),
    ("vkCmdBindVertexBuffers2EXT", crate::Function(vkCmdBindVertexBuffers2 as *const ())),
    ("vkCmdBlitImage", crate::Function(vkCmdBlitImage as *const ())),
    ("vkCmdBlitImage2", crate::Function(vkCmdBlitImage2 as *const ())),
    ("vkCmdBlitImage2KHR", crate::Function(vkCmdBlitImage2 as *const ())),
    ("vkCmdClearAttachments", crate::Function(vkCmdClearAttachments as *const ())),
    ("vkCmdClearColorImage", crate::Function(vkCmdClearColorImage as *const ())),
    ("vkCmdClearDepthStencilImage", crate::Function(vkCmdClearDepthStencilImage as *const ())),
    ("vkCmdCopyAccelerationStructureKHR", crate::Function(vkCmdCopyAccelerationStructureKHR as *const ())),
    ("vkCmdCopyAccelerationStructureToMemoryKHR", crate::Function(vkCmdCopyAccelerationStructureToMemoryKHR as *const ())),
    ("vkCmdCopyBuffer", crate::Function(vkCmdCopyBuffer as *const ())),
    ("vkCmdCopyBuffer2", crate::Function(vkCmdCopyBuffer2 as *const ())),
    ("vkCmdCopyBuffer2KHR", crate::Function(vkCmdCopyBuffer2 as *const ())),
    ("vkCmdCopyBufferToImage", crate::Function(vkCmdCopyBufferToImage as *const ())),
    ("vkCmdCopyBufferToImage2", crate::Function(vkCmdCopyBufferToImage2 as *const ())),
    ("vkCmdCopyBufferToImage2KHR", crate::Function(vkCmdCopyBufferToImage2 as *const ())),
    ("vkCmdCopyImage", crate::Function(vkCmdCopyImage as *const ())),
    ("vkCmdCopyImage2", crate::Function(vkCmdCopyImage2 as *const ())),
    ("vkCmdCopyImage2KHR", crate::Function(vkCmdCopyImage2 as *const ())),
    ("vkCmdCopyImageToBuffer", crate::Function(vkCmdCopyImageToBuffer as *const ())),
    ("vkCmdCopyImageToBuffer2", crate::Function(vkCmdCopyImageToBuffer2 as *const ())),
    ("vkCmdCopyImageToBuffer2KHR", crate::Function(vkCmdCopyImageToBuffer2 as *const ())),
    ("vkCmdCopyMemoryToAccelerationStructureKHR", crate::Function(vkCmdCopyMemoryToAccelerationStructureKHR as *const ())),
    ("vkCmdCopyQueryPoolResults", crate::Function(vkCmdCopyQueryPoolResults as *const ())),
    ("vkCmdDispatch", crate::Function(vkCmdDispatch as *const ())),
    ("vkCmdDispatchBase", crate::Function(vkCmdDispatchBase as *const ())),
    ("vkCmdDispatchBaseKHR", crate::Function(vkCmdDispatchBase as *const ())),
    ("vkCmdDispatchIndirect", crate::Function(vkCmdDispatchIndirect as *const ())),
    ("vkCmdDraw", crate::Function(vkCmdDraw as *const ())),
    ("vkCmdDrawIndexed", crate::Function(vkCmdDrawIndexed as *const ())),
    ("vkCmdDrawIndexedIndirect", crate::Function(vkCmdDrawIndexedIndirect as *const ())),
    ("vkCmdDrawIndexedIndirectCount", crate::Function(vkCmdDrawIndexedIndirectCount as *const ())),
    ("vkCmdDrawIndexedIndirectCountAMD", crate::Function(vkCmdDrawIndexedIndirectCount as *const ())),
    ("vkCmdDrawIndexedIndirectCountKHR", crate::Function(vkCmdDrawIndexedIndirectCount as *const ())),
    ("vkCmdDrawIndirect", crate::Function(vkCmdDrawIndirect as *const ())),
    ("vkCmdDrawIndirectByteCountEXT", crate::Function(vkCmdDrawIndirectByteCountEXT as *const ())),
    ("vkCmdDrawIndirectCount", crate::Function(vkCmdDrawIndirectCount as *const ())),
    ("vkCmdDrawIndirectCountAMD", crate::Function(vkCmdDrawIndirectCount as *const ())),
    ("vkCmdDrawIndirectCountKHR", crate::Function(vkCmdDrawIndirectCount as *const ())),
    ("vkCmdDrawMultiEXT", crate::Function(vkCmdDrawMultiEXT as *const ())),
    ("vkCmdDrawMultiIndexedEXT", crate::Function(vkCmdDrawMultiIndexedEXT as *const ())),
    ("vkCmdEndConditionalRenderingEXT", crate::Function(vkCmdEndConditionalRenderingEXT as *const ())),
    ("vkCmdEndQuery", crate::Function(vkCmdEndQuery as *const ())),
    ("vkCmdEndQueryIndexedEXT", crate::Function(vkCmdEndQueryIndexedEXT as *const ())),
    ("vkCmdEndRenderPass", crate::Function(vkCmdEndRenderPass as *const ())),
    ("vkCmdEndRenderPass2", crate::Function(vkCmdEndRenderPass2 as *const ())),
    ("vkCmdEndRenderPass2KHR", crate::Function(vkCmdEndRenderPass2 as *const ())),
    ("vkCmdEndRendering", crate::Function(vkCmdEndRendering as *const ())),
    ("vkCmdEndRenderingKHR", crate::Function(vkCmdEndRendering as *const ())),
    ("vkCmdEndTransformFeedbackEXT", crate::Function(vkCmdEndTransformFeedbackEXT as *const ())),
    ("vkCmdExecuteCommands", crate::Function(vkCmdExecuteCommands as *const ())),
    ("vkCmdFillBuffer", crate::Function(vkCmdFillBuffer as *const ())),
    ("vkCmdNextSubpass", crate::Function(vkCmdNextSubpass as *const ())),
    ("vkCmdNextSubpass2", crate::Function(vkCmdNextSubpass2 as *const ())),
    ("vkCmdNextSubpass2KHR", crate::Function(vkCmdNextSubpass2 as *const ())),
    ("vkCmdPipelineBarrier", crate::Function(vkCmdPipelineBarrier as *const ())),
    ("vkCmdPipelineBarrier2", crate::Function(vkCmdPipelineBarrier2 as *const ())),
    ("vkCmdPipelineBarrier2KHR", crate::Function(vkCmdPipelineBarrier2 as *const ())),
    ("vkCmdPushConstants", crate::Function(vkCmdPushConstants as *const ())),
    ("vkCmdPushConstants2", crate::Function(vkCmdPushConstants2 as *const ())),
    ("vkCmdPushConstants2KHR", crate::Function(vkCmdPushConstants2 as *const ())),
    ("vkCmdPushDescriptorSet", crate::Function(vkCmdPushDescriptorSet as *const ())),
    ("vkCmdPushDescriptorSet2", crate::Function(vkCmdPushDescriptorSet2 as *const ())),
    ("vkCmdPushDescriptorSet2KHR", crate::Function(vkCmdPushDescriptorSet2 as *const ())),
    ("vkCmdPushDescriptorSetKHR", crate::Function(vkCmdPushDescriptorSet as *const ())),
    ("vkCmdPushDescriptorSetWithTemplate", crate::Function(crate::descriptors::vkCmdPushDescriptorSetWithTemplate as *const ())),
    ("vkCmdPushDescriptorSetWithTemplate2", crate::Function(crate::descriptors::vkCmdPushDescriptorSetWithTemplate2 as *const ())),
    ("vkCmdPushDescriptorSetWithTemplate2KHR", crate::Function(crate::descriptors::vkCmdPushDescriptorSetWithTemplate2 as *const ())),
    ("vkCmdPushDescriptorSetWithTemplateKHR", crate::Function(crate::descriptors::vkCmdPushDescriptorSetWithTemplate as *const ())),
    ("vkCmdResetEvent", crate::Function(vkCmdResetEvent as *const ())),
    ("vkCmdResetEvent2", crate::Function(vkCmdResetEvent2 as *const ())),
    ("vkCmdResetEvent2KHR", crate::Function(vkCmdResetEvent2 as *const ())),
    ("vkCmdResetQueryPool", crate::Function(vkCmdResetQueryPool as *const ())),
    ("vkCmdResolveImage", crate::Function(vkCmdResolveImage as *const ())),
    ("vkCmdResolveImage2", crate::Function(vkCmdResolveImage2 as *const ())),
    ("vkCmdResolveImage2KHR", crate::Function(vkCmdResolveImage2 as *const ())),
    ("vkCmdSetAlphaToCoverageEnableEXT", crate::Function(vkCmdSetAlphaToCoverageEnableEXT as *const ())),
    ("vkCmdSetAlphaToOneEnableEXT", crate::Function(vkCmdSetAlphaToOneEnableEXT as *const ())),
    ("vkCmdSetAttachmentFeedbackLoopEnableEXT", crate::Function(vkCmdSetAttachmentFeedbackLoopEnableEXT as *const ())),
    ("vkCmdSetBlendConstants", crate::Function(vkCmdSetBlendConstants as *const ())),
    ("vkCmdSetColorBlendAdvancedEXT", crate::Function(vkCmdSetColorBlendAdvancedEXT as *const ())),
    ("vkCmdSetColorBlendEnableEXT", crate::Function(vkCmdSetColorBlendEnableEXT as *const ())),
    ("vkCmdSetColorBlendEquationEXT", crate::Function(vkCmdSetColorBlendEquationEXT as *const ())),
    ("vkCmdSetColorWriteEnableEXT", crate::Function(vkCmdSetColorWriteEnableEXT as *const ())),
    ("vkCmdSetColorWriteMaskEXT", crate::Function(vkCmdSetColorWriteMaskEXT as *const ())),
    ("vkCmdSetConservativeRasterizationModeEXT", crate::Function(vkCmdSetConservativeRasterizationModeEXT as *const ())),
    ("vkCmdSetCullMode", crate::Function(vkCmdSetCullMode as *const ())),
    ("vkCmdSetCullModeEXT", crate::Function(vkCmdSetCullMode as *const ())),
    ("vkCmdSetDepthBias", crate::Function(vkCmdSetDepthBias as *const ())),
    ("vkCmdSetDepthBias2EXT", crate::Function(vkCmdSetDepthBias2EXT as *const ())),
    ("vkCmdSetDepthBiasEnable", crate::Function(vkCmdSetDepthBiasEnable as *const ())),
    ("vkCmdSetDepthBiasEnableEXT", crate::Function(vkCmdSetDepthBiasEnable as *const ())),
    ("vkCmdSetDepthBounds", crate::Function(vkCmdSetDepthBounds as *const ())),
    ("vkCmdSetDepthBoundsTestEnable", crate::Function(vkCmdSetDepthBoundsTestEnable as *const ())),
    ("vkCmdSetDepthBoundsTestEnableEXT", crate::Function(vkCmdSetDepthBoundsTestEnable as *const ())),
    ("vkCmdSetDepthClampEnableEXT", crate::Function(vkCmdSetDepthClampEnableEXT as *const ())),
    ("vkCmdSetDepthClampRangeEXT", crate::Function(vkCmdSetDepthClampRangeEXT as *const ())),
    ("vkCmdSetDepthClipEnableEXT", crate::Function(vkCmdSetDepthClipEnableEXT as *const ())),
    ("vkCmdSetDepthClipNegativeOneToOneEXT", crate::Function(vkCmdSetDepthClipNegativeOneToOneEXT as *const ())),
    ("vkCmdSetDepthCompareOp", crate::Function(vkCmdSetDepthCompareOp as *const ())),
    ("vkCmdSetDepthCompareOpEXT", crate::Function(vkCmdSetDepthCompareOp as *const ())),
    ("vkCmdSetDepthTestEnable", crate::Function(vkCmdSetDepthTestEnable as *const ())),
    ("vkCmdSetDepthTestEnableEXT", crate::Function(vkCmdSetDepthTestEnable as *const ())),
    ("vkCmdSetDepthWriteEnable", crate::Function(vkCmdSetDepthWriteEnable as *const ())),
    ("vkCmdSetDepthWriteEnableEXT", crate::Function(vkCmdSetDepthWriteEnable as *const ())),
    ("vkCmdSetDeviceMask", crate::Function(vkCmdSetDeviceMask as *const ())),
    ("vkCmdSetDeviceMaskKHR", crate::Function(vkCmdSetDeviceMask as *const ())),
    ("vkCmdSetEvent", crate::Function(vkCmdSetEvent as *const ())),
    ("vkCmdSetEvent2", crate::Function(vkCmdSetEvent2 as *const ())),
    ("vkCmdSetEvent2KHR", crate::Function(vkCmdSetEvent2 as *const ())),
    ("vkCmdSetExtraPrimitiveOverestimationSizeEXT", crate::Function(vkCmdSetExtraPrimitiveOverestimationSizeEXT as *const ())),
    ("vkCmdSetFragmentShadingRateKHR", crate::Function(vkCmdSetFragmentShadingRateKHR as *const ())),
    ("vkCmdSetFrontFace", crate::Function(vkCmdSetFrontFace as *const ())),
    ("vkCmdSetFrontFaceEXT", crate::Function(vkCmdSetFrontFace as *const ())),
    ("vkCmdSetLineRasterizationModeEXT", crate::Function(vkCmdSetLineRasterizationModeEXT as *const ())),
    ("vkCmdSetLineStipple", crate::Function(vkCmdSetLineStipple as *const ())),
    ("vkCmdSetLineStippleEXT", crate::Function(vkCmdSetLineStipple as *const ())),
    ("vkCmdSetLineStippleEnableEXT", crate::Function(vkCmdSetLineStippleEnableEXT as *const ())),
    ("vkCmdSetLineStippleKHR", crate::Function(vkCmdSetLineStipple as *const ())),
    ("vkCmdSetLineWidth", crate::Function(vkCmdSetLineWidth as *const ())),
    ("vkCmdSetLogicOpEXT", crate::Function(vkCmdSetLogicOpEXT as *const ())),
    ("vkCmdSetLogicOpEnableEXT", crate::Function(vkCmdSetLogicOpEnableEXT as *const ())),
    ("vkCmdSetPatchControlPointsEXT", crate::Function(vkCmdSetPatchControlPointsEXT as *const ())),
    ("vkCmdSetPolygonModeEXT", crate::Function(vkCmdSetPolygonModeEXT as *const ())),
    ("vkCmdSetPrimitiveRestartEnable", crate::Function(vkCmdSetPrimitiveRestartEnable as *const ())),
    ("vkCmdSetPrimitiveRestartEnableEXT", crate::Function(vkCmdSetPrimitiveRestartEnable as *const ())),
    ("vkCmdSetPrimitiveTopology", crate::Function(vkCmdSetPrimitiveTopology as *const ())),
    ("vkCmdSetPrimitiveTopologyEXT", crate::Function(vkCmdSetPrimitiveTopology as *const ())),
    ("vkCmdSetProvokingVertexModeEXT", crate::Function(vkCmdSetProvokingVertexModeEXT as *const ())),
    ("vkCmdSetRasterizationSamplesEXT", crate::Function(vkCmdSetRasterizationSamplesEXT as *const ())),
    ("vkCmdSetRasterizationStreamEXT", crate::Function(vkCmdSetRasterizationStreamEXT as *const ())),
    ("vkCmdSetRasterizerDiscardEnable", crate::Function(vkCmdSetRasterizerDiscardEnable as *const ())),
    ("vkCmdSetRasterizerDiscardEnableEXT", crate::Function(vkCmdSetRasterizerDiscardEnable as *const ())),
    ("vkCmdSetRayTracingPipelineStackSizeKHR", crate::Function(vkCmdSetRayTracingPipelineStackSizeKHR as *const ())),
    ("vkCmdSetRenderingAttachmentLocations", crate::Function(vkCmdSetRenderingAttachmentLocations as *const ())),
    ("vkCmdSetRenderingAttachmentLocationsKHR", crate::Function(vkCmdSetRenderingAttachmentLocations as *const ())),
    ("vkCmdSetRenderingInputAttachmentIndices", crate::Function(vkCmdSetRenderingInputAttachmentIndices as *const ())),
    ("vkCmdSetRenderingInputAttachmentIndicesKHR", crate::Function(vkCmdSetRenderingInputAttachmentIndices as *const ())),
    ("vkCmdSetSampleLocationsEXT", crate::Function(vkCmdSetSampleLocationsEXT as *const ())),
    ("vkCmdSetSampleLocationsEnableEXT", crate::Function(vkCmdSetSampleLocationsEnableEXT as *const ())),
    ("vkCmdSetSampleMaskEXT", crate::Function(vkCmdSetSampleMaskEXT as *const ())),
    ("vkCmdSetScissor", crate::Function(vkCmdSetScissor as *const ())),
    ("vkCmdSetScissorWithCount", crate::Function(vkCmdSetScissorWithCount as *const ())),
    ("vkCmdSetScissorWithCountEXT", crate::Function(vkCmdSetScissorWithCount as *const ())),
    ("vkCmdSetStencilCompareMask", crate::Function(vkCmdSetStencilCompareMask as *const ())),
    ("vkCmdSetStencilOp", crate::Function(vkCmdSetStencilOp as *const ())),
    ("vkCmdSetStencilOpEXT", crate::Function(vkCmdSetStencilOp as *const ())),
    ("vkCmdSetStencilReference", crate::Function(vkCmdSetStencilReference as *const ())),
    ("vkCmdSetStencilTestEnable", crate::Function(vkCmdSetStencilTestEnable as *const ())),
    ("vkCmdSetStencilTestEnableEXT", crate::Function(vkCmdSetStencilTestEnable as *const ())),
    ("vkCmdSetStencilWriteMask", crate::Function(vkCmdSetStencilWriteMask as *const ())),
    ("vkCmdSetTessellationDomainOriginEXT", crate::Function(vkCmdSetTessellationDomainOriginEXT as *const ())),
    ("vkCmdSetVertexInputEXT", crate::Function(vkCmdSetVertexInputEXT as *const ())),
    ("vkCmdSetViewport", crate::Function(vkCmdSetViewport as *const ())),
    ("vkCmdSetViewportWithCount", crate::Function(vkCmdSetViewportWithCount as *const ())),
    ("vkCmdSetViewportWithCountEXT", crate::Function(vkCmdSetViewportWithCount as *const ())),
    ("vkCmdTraceRaysIndirect2KHR", crate::Function(vkCmdTraceRaysIndirect2KHR as *const ())),
    ("vkCmdTraceRaysIndirectKHR", crate::Function(vkCmdTraceRaysIndirectKHR as *const ())),
    ("vkCmdTraceRaysKHR", crate::Function(vkCmdTraceRaysKHR as *const ())),
    ("vkCmdUpdateBuffer", crate::Function(vkCmdUpdateBuffer as *const ())),
    ("vkCmdWaitEvents", crate::Function(vkCmdWaitEvents as *const ())),
    ("vkCmdWaitEvents2", crate::Function(vkCmdWaitEvents2 as *const ())),
    ("vkCmdWaitEvents2KHR", crate::Function(vkCmdWaitEvents2 as *const ())),
    ("vkCmdWriteAccelerationStructuresPropertiesKHR", crate::Function(vkCmdWriteAccelerationStructuresPropertiesKHR as *const ())),
    ("vkCmdWriteTimestamp", crate::Function(vkCmdWriteTimestamp as *const ())),
    ("vkCmdWriteTimestamp2", crate::Function(vkCmdWriteTimestamp2 as *const ())),
    ("vkCmdWriteTimestamp2KHR", crate::Function(vkCmdWriteTimestamp2 as *const ())),
    ("vkCopyAccelerationStructureKHR", crate::Function(vkCopyAccelerationStructureKHR as *const ())),
    ("vkCopyImageToImage", crate::Function(vkCopyImageToImage as *const ())),
    ("vkCopyImageToImageEXT", crate::Function(vkCopyImageToImage as *const ())),
    ("vkCreateAccelerationStructureKHR", crate::Function(vkCreateAccelerationStructureKHR as *const ())),
    ("vkCreateBuffer", crate::Function(vkCreateBuffer as *const ())),
    ("vkCreateBufferView", crate::Function(vkCreateBufferView as *const ())),
    ("vkCreateCommandPool", crate::Function(vkCreateCommandPool as *const ())),
    ("vkCreateComputePipelines", crate::Function(vkCreateComputePipelines as *const ())),
    ("vkCreateDeferredOperationKHR", crate::Function(vkCreateDeferredOperationKHR as *const ())),
    ("vkCreateDescriptorPool", crate::Function(vkCreateDescriptorPool as *const ())),
    ("vkCreateDescriptorSetLayout", crate::Function(vkCreateDescriptorSetLayout as *const ())),
    ("vkCreateDescriptorUpdateTemplate", crate::Function(crate::descriptors::vkCreateDescriptorUpdateTemplate as *const ())),
    ("vkCreateDescriptorUpdateTemplateKHR", crate::Function(crate::descriptors::vkCreateDescriptorUpdateTemplate as *const ())),
    ("vkCreateDevice", crate::Function(crate::device::vkCreateDevice as *const ())),
    ("vkCreateEvent", crate::Function(vkCreateEvent as *const ())),
    ("vkCreateFence", crate::Function(vkCreateFence as *const ())),
    ("vkCreateFramebuffer", crate::Function(vkCreateFramebuffer as *const ())),
    ("vkCreateGraphicsPipelines", crate::Function(crate::pipeline::vkCreateGraphicsPipelines as *const ())),
    ("vkCreateImage", crate::Function(vkCreateImage as *const ())),
    ("vkCreateImageView", crate::Function(crate::descriptors::vkCreateImageView as *const ())),
    ("vkCreateInstance", crate::Function(crate::instance::vkCreateInstance as *const ())),
    ("vkCreatePipelineCache", crate::Function(vkCreatePipelineCache as *const ())),
    ("vkCreatePipelineLayout", crate::Function(vkCreatePipelineLayout as *const ())),
    ("vkCreatePrivateDataSlot", crate::Function(crate::private::vkCreatePrivateDataSlot as *const ())),
    ("vkCreatePrivateDataSlotEXT", crate::Function(crate::private::vkCreatePrivateDataSlot as *const ())),
    ("vkCreateQueryPool", crate::Function(vkCreateQueryPool as *const ())),
    ("vkCreateRayTracingPipelinesKHR", crate::Function(vkCreateRayTracingPipelinesKHR as *const ())),
    ("vkCreateRenderPass", crate::Function(vkCreateRenderPass as *const ())),
    ("vkCreateRenderPass2", crate::Function(vkCreateRenderPass2 as *const ())),
    ("vkCreateRenderPass2KHR", crate::Function(vkCreateRenderPass2 as *const ())),
    ("vkCreateSampler", crate::Function(crate::descriptors::vkCreateSampler as *const ())),
    ("vkCreateSamplerYcbcrConversion", crate::Function(vkCreateSamplerYcbcrConversion as *const ())),
    ("vkCreateSamplerYcbcrConversionKHR", crate::Function(vkCreateSamplerYcbcrConversion as *const ())),
    ("vkCreateSemaphore", crate::Function(vkCreateSemaphore as *const ())),
    ("vkCreateShaderModule", crate::Function(vkCreateShaderModule as *const ())),
    ("vkCreateSwapchainKHR", crate::Function(crate::present::vkCreateSwapchainKHR as *const ())),
    ("vkCreateWin32SurfaceKHR", crate::Function(crate::present::vkCreateWin32SurfaceKHR as *const ())),
    ("vkDeferredOperationJoinKHR", crate::Function(vkDeferredOperationJoinKHR as *const ())),
    ("vkDestroyAccelerationStructureKHR", crate::Function(vkDestroyAccelerationStructureKHR as *const ())),
    ("vkDestroyBuffer", crate::Function(vkDestroyBuffer as *const ())),
    ("vkDestroyBufferView", crate::Function(vkDestroyBufferView as *const ())),
    ("vkDestroyCommandPool", crate::Function(crate::record::vkDestroyCommandPool as *const ())),
    ("vkDestroyDeferredOperationKHR", crate::Function(vkDestroyDeferredOperationKHR as *const ())),
    ("vkDestroyDescriptorPool", crate::Function(vkDestroyDescriptorPool as *const ())),
    ("vkDestroyDescriptorSetLayout", crate::Function(vkDestroyDescriptorSetLayout as *const ())),
    ("vkDestroyDescriptorUpdateTemplate", crate::Function(crate::descriptors::vkDestroyDescriptorUpdateTemplate as *const ())),
    ("vkDestroyDescriptorUpdateTemplateKHR", crate::Function(crate::descriptors::vkDestroyDescriptorUpdateTemplate as *const ())),
    ("vkDestroyDevice", crate::Function(crate::device::vkDestroyDevice as *const ())),
    ("vkDestroyEvent", crate::Function(vkDestroyEvent as *const ())),
    ("vkDestroyFence", crate::Function(vkDestroyFence as *const ())),
    ("vkDestroyFramebuffer", crate::Function(vkDestroyFramebuffer as *const ())),
    ("vkDestroyImage", crate::Function(vkDestroyImage as *const ())),
    ("vkDestroyImageView", crate::Function(crate::descriptors::vkDestroyImageView as *const ())),
    ("vkDestroyInstance", crate::Function(crate::instance::vkDestroyInstance as *const ())),
    ("vkDestroyPipeline", crate::Function(vkDestroyPipeline as *const ())),
    ("vkDestroyPipelineCache", crate::Function(vkDestroyPipelineCache as *const ())),
    ("vkDestroyPipelineLayout", crate::Function(vkDestroyPipelineLayout as *const ())),
    ("vkDestroyPrivateDataSlot", crate::Function(crate::private::vkDestroyPrivateDataSlot as *const ())),
    ("vkDestroyPrivateDataSlotEXT", crate::Function(crate::private::vkDestroyPrivateDataSlot as *const ())),
    ("vkDestroyQueryPool", crate::Function(vkDestroyQueryPool as *const ())),
    ("vkDestroyRenderPass", crate::Function(vkDestroyRenderPass as *const ())),
    ("vkDestroySampler", crate::Function(crate::descriptors::vkDestroySampler as *const ())),
    ("vkDestroySamplerYcbcrConversion", crate::Function(vkDestroySamplerYcbcrConversion as *const ())),
    ("vkDestroySamplerYcbcrConversionKHR", crate::Function(vkDestroySamplerYcbcrConversion as *const ())),
    ("vkDestroySemaphore", crate::Function(vkDestroySemaphore as *const ())),
    ("vkDestroyShaderModule", crate::Function(vkDestroyShaderModule as *const ())),
    ("vkDestroySurfaceKHR", crate::Function(crate::present::vkDestroySurfaceKHR as *const ())),
    ("vkDestroySwapchainKHR", crate::Function(crate::present::vkDestroySwapchainKHR as *const ())),
    ("vkDeviceWaitIdle", crate::Function(crate::wait::vkDeviceWaitIdle as *const ())),
    ("vkEndCommandBuffer", crate::Function(crate::record::vkEndCommandBuffer as *const ())),
    ("vkEnumerateDeviceExtensionProperties", crate::Function(crate::instance::vkEnumerateDeviceExtensionProperties as *const ())),
    ("vkEnumerateDeviceLayerProperties", crate::Function(crate::instance::vkEnumerateDeviceLayerProperties as *const ())),
    ("vkEnumerateInstanceExtensionProperties", crate::Function(crate::instance::vkEnumerateInstanceExtensionProperties as *const ())),
    ("vkEnumerateInstanceLayerProperties", crate::Function(crate::instance::vkEnumerateInstanceLayerProperties as *const ())),
    ("vkEnumerateInstanceVersion", crate::Function(crate::instance::vkEnumerateInstanceVersion as *const ())),
    ("vkEnumeratePhysicalDeviceGroups", crate::Function(crate::instance::vkEnumeratePhysicalDeviceGroups as *const ())),
    ("vkEnumeratePhysicalDeviceGroupsKHR", crate::Function(crate::instance::vkEnumeratePhysicalDeviceGroups as *const ())),
    ("vkEnumeratePhysicalDevices", crate::Function(crate::instance::vkEnumeratePhysicalDevices as *const ())),
    ("vkFlushMappedMemoryRanges", crate::Function(crate::memory::vkFlushMappedMemoryRanges as *const ())),
    ("vkFreeCommandBuffers", crate::Function(crate::record::vkFreeCommandBuffers as *const ())),
    ("vkFreeDescriptorSets", crate::Function(vkFreeDescriptorSets as *const ())),
    ("vkFreeMemory", crate::Function(crate::memory::vkFreeMemory as *const ())),
    ("vkGetAccelerationStructureDeviceAddressKHR", crate::Function(vkGetAccelerationStructureDeviceAddressKHR as *const ())),
    ("vkGetBufferDeviceAddress", crate::Function(vkGetBufferDeviceAddress as *const ())),
    ("vkGetBufferDeviceAddressEXT", crate::Function(vkGetBufferDeviceAddress as *const ())),
    ("vkGetBufferDeviceAddressKHR", crate::Function(vkGetBufferDeviceAddress as *const ())),
    ("vkGetBufferMemoryRequirements", crate::Function(vkGetBufferMemoryRequirements as *const ())),
    ("vkGetBufferMemoryRequirements2", crate::Function(vkGetBufferMemoryRequirements2 as *const ())),
    ("vkGetBufferMemoryRequirements2KHR", crate::Function(vkGetBufferMemoryRequirements2 as *const ())),
    ("vkGetBufferOpaqueCaptureAddress", crate::Function(vkGetBufferOpaqueCaptureAddress as *const ())),
    ("vkGetBufferOpaqueCaptureAddressKHR", crate::Function(vkGetBufferOpaqueCaptureAddress as *const ())),
    ("vkGetCalibratedTimestampsEXT", crate::Function(vkGetCalibratedTimestampsKHR as *const ())),
    ("vkGetCalibratedTimestampsKHR", crate::Function(vkGetCalibratedTimestampsKHR as *const ())),
    ("vkGetDeferredOperationMaxConcurrencyKHR", crate::Function(vkGetDeferredOperationMaxConcurrencyKHR as *const ())),
    ("vkGetDeferredOperationResultKHR", crate::Function(vkGetDeferredOperationResultKHR as *const ())),
    ("vkGetDescriptorSetLayoutSupport", crate::Function(vkGetDescriptorSetLayoutSupport as *const ())),
    ("vkGetDescriptorSetLayoutSupportKHR", crate::Function(vkGetDescriptorSetLayoutSupport as *const ())),
    ("vkGetDeviceAccelerationStructureCompatibilityKHR", crate::Function(vkGetDeviceAccelerationStructureCompatibilityKHR as *const ())),
    ("vkGetDeviceBufferMemoryRequirements", crate::Function(vkGetDeviceBufferMemoryRequirements as *const ())),
    ("vkGetDeviceBufferMemoryRequirementsKHR", crate::Function(vkGetDeviceBufferMemoryRequirements as *const ())),
    ("vkGetDeviceGroupPeerMemoryFeatures", crate::Function(vkGetDeviceGroupPeerMemoryFeatures as *const ())),
    ("vkGetDeviceGroupPeerMemoryFeaturesKHR", crate::Function(vkGetDeviceGroupPeerMemoryFeatures as *const ())),
    ("vkGetDeviceGroupPresentCapabilitiesKHR", crate::Function(crate::present::vkGetDeviceGroupPresentCapabilitiesKHR as *const ())),
    ("vkGetDeviceGroupSurfacePresentModesKHR", crate::Function(crate::present::vkGetDeviceGroupSurfacePresentModesKHR as *const ())),
    ("vkGetDeviceImageMemoryRequirements", crate::Function(vkGetDeviceImageMemoryRequirements as *const ())),
    ("vkGetDeviceImageMemoryRequirementsKHR", crate::Function(vkGetDeviceImageMemoryRequirements as *const ())),
    ("vkGetDeviceImageSparseMemoryRequirements", crate::Function(vkGetDeviceImageSparseMemoryRequirements as *const ())),
    ("vkGetDeviceImageSparseMemoryRequirementsKHR", crate::Function(vkGetDeviceImageSparseMemoryRequirements as *const ())),
    ("vkGetDeviceImageSubresourceLayout", crate::Function(vkGetDeviceImageSubresourceLayout as *const ())),
    ("vkGetDeviceImageSubresourceLayoutKHR", crate::Function(vkGetDeviceImageSubresourceLayout as *const ())),
    ("vkGetDeviceMemoryCommitment", crate::Function(vkGetDeviceMemoryCommitment as *const ())),
    ("vkGetDeviceMemoryOpaqueCaptureAddress", crate::Function(vkGetDeviceMemoryOpaqueCaptureAddress as *const ())),
    ("vkGetDeviceMemoryOpaqueCaptureAddressKHR", crate::Function(vkGetDeviceMemoryOpaqueCaptureAddress as *const ())),
    ("vkGetDeviceProcAddr", crate::Function(crate::vkGetDeviceProcAddr as *const ())),
    ("vkGetDeviceQueue", crate::Function(crate::device::vkGetDeviceQueue as *const ())),
    ("vkGetDeviceQueue2", crate::Function(crate::device::vkGetDeviceQueue2 as *const ())),
    ("vkGetEventStatus", crate::Function(vkGetEventStatus as *const ())),
    ("vkGetFenceStatus", crate::Function(vkGetFenceStatus as *const ())),
    ("vkGetImageDrmFormatModifierPropertiesEXT", crate::Function(vkGetImageDrmFormatModifierPropertiesEXT as *const ())),
    ("vkGetImageMemoryRequirements", crate::Function(vkGetImageMemoryRequirements as *const ())),
    ("vkGetImageMemoryRequirements2", crate::Function(vkGetImageMemoryRequirements2 as *const ())),
    ("vkGetImageMemoryRequirements2KHR", crate::Function(vkGetImageMemoryRequirements2 as *const ())),
    ("vkGetImageSparseMemoryRequirements", crate::Function(vkGetImageSparseMemoryRequirements as *const ())),
    ("vkGetImageSparseMemoryRequirements2", crate::Function(vkGetImageSparseMemoryRequirements2 as *const ())),
    ("vkGetImageSparseMemoryRequirements2KHR", crate::Function(vkGetImageSparseMemoryRequirements2 as *const ())),
    ("vkGetImageSubresourceLayout", crate::Function(vkGetImageSubresourceLayout as *const ())),
    ("vkGetImageSubresourceLayout2", crate::Function(vkGetImageSubresourceLayout2 as *const ())),
    ("vkGetImageSubresourceLayout2EXT", crate::Function(vkGetImageSubresourceLayout2 as *const ())),
    ("vkGetImageSubresourceLayout2KHR", crate::Function(vkGetImageSubresourceLayout2 as *const ())),
    ("vkGetInstanceProcAddr", crate::Function(crate::vkGetInstanceProcAddr as *const ())),
    ("vkGetPhysicalDeviceCalibrateableTimeDomainsEXT", crate::Function(vkGetPhysicalDeviceCalibrateableTimeDomainsKHR as *const ())),
    ("vkGetPhysicalDeviceCalibrateableTimeDomainsKHR", crate::Function(vkGetPhysicalDeviceCalibrateableTimeDomainsKHR as *const ())),
    ("vkGetPhysicalDeviceExternalBufferProperties", crate::Function(vkGetPhysicalDeviceExternalBufferProperties as *const ())),
    ("vkGetPhysicalDeviceExternalBufferPropertiesKHR", crate::Function(vkGetPhysicalDeviceExternalBufferProperties as *const ())),
    ("vkGetPhysicalDeviceExternalFenceProperties", crate::Function(vkGetPhysicalDeviceExternalFenceProperties as *const ())),
    ("vkGetPhysicalDeviceExternalFencePropertiesKHR", crate::Function(vkGetPhysicalDeviceExternalFenceProperties as *const ())),
    ("vkGetPhysicalDeviceExternalSemaphoreProperties", crate::Function(vkGetPhysicalDeviceExternalSemaphoreProperties as *const ())),
    ("vkGetPhysicalDeviceExternalSemaphorePropertiesKHR", crate::Function(vkGetPhysicalDeviceExternalSemaphoreProperties as *const ())),
    ("vkGetPhysicalDeviceFeatures", crate::Function(vkGetPhysicalDeviceFeatures as *const ())),
    ("vkGetPhysicalDeviceFeatures2", crate::Function(crate::instance::vkGetPhysicalDeviceFeatures2 as *const ())),
    ("vkGetPhysicalDeviceFeatures2KHR", crate::Function(crate::instance::vkGetPhysicalDeviceFeatures2 as *const ())),
    ("vkGetPhysicalDeviceFormatProperties", crate::Function(vkGetPhysicalDeviceFormatProperties as *const ())),
    ("vkGetPhysicalDeviceFormatProperties2", crate::Function(vkGetPhysicalDeviceFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceFormatProperties2KHR", crate::Function(vkGetPhysicalDeviceFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceFragmentShadingRatesKHR", crate::Function(vkGetPhysicalDeviceFragmentShadingRatesKHR as *const ())),
    ("vkGetPhysicalDeviceImageFormatProperties", crate::Function(vkGetPhysicalDeviceImageFormatProperties as *const ())),
    ("vkGetPhysicalDeviceImageFormatProperties2", crate::Function(vkGetPhysicalDeviceImageFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceImageFormatProperties2KHR", crate::Function(vkGetPhysicalDeviceImageFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceMemoryProperties", crate::Function(crate::instance::vkGetPhysicalDeviceMemoryProperties as *const ())),
    ("vkGetPhysicalDeviceMemoryProperties2", crate::Function(crate::instance::vkGetPhysicalDeviceMemoryProperties2 as *const ())),
    ("vkGetPhysicalDeviceMemoryProperties2KHR", crate::Function(crate::instance::vkGetPhysicalDeviceMemoryProperties2 as *const ())),
    ("vkGetPhysicalDeviceMultisamplePropertiesEXT", crate::Function(vkGetPhysicalDeviceMultisamplePropertiesEXT as *const ())),
    ("vkGetPhysicalDevicePresentRectanglesKHR", crate::Function(crate::present::vkGetPhysicalDevicePresentRectanglesKHR as *const ())),
    ("vkGetPhysicalDeviceProperties", crate::Function(vkGetPhysicalDeviceProperties as *const ())),
    ("vkGetPhysicalDeviceProperties2", crate::Function(vkGetPhysicalDeviceProperties2 as *const ())),
    ("vkGetPhysicalDeviceProperties2KHR", crate::Function(vkGetPhysicalDeviceProperties2 as *const ())),
    ("vkGetPhysicalDeviceQueueFamilyProperties", crate::Function(vkGetPhysicalDeviceQueueFamilyProperties as *const ())),
    ("vkGetPhysicalDeviceQueueFamilyProperties2", crate::Function(vkGetPhysicalDeviceQueueFamilyProperties2 as *const ())),
    ("vkGetPhysicalDeviceQueueFamilyProperties2KHR", crate::Function(vkGetPhysicalDeviceQueueFamilyProperties2 as *const ())),
    ("vkGetPhysicalDeviceSparseImageFormatProperties", crate::Function(vkGetPhysicalDeviceSparseImageFormatProperties as *const ())),
    ("vkGetPhysicalDeviceSparseImageFormatProperties2", crate::Function(vkGetPhysicalDeviceSparseImageFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceSparseImageFormatProperties2KHR", crate::Function(vkGetPhysicalDeviceSparseImageFormatProperties2 as *const ())),
    ("vkGetPhysicalDeviceSurfaceCapabilities2KHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfaceCapabilities2KHR as *const ())),
    ("vkGetPhysicalDeviceSurfaceCapabilitiesKHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfaceCapabilitiesKHR as *const ())),
    ("vkGetPhysicalDeviceSurfaceFormats2KHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfaceFormats2KHR as *const ())),
    ("vkGetPhysicalDeviceSurfaceFormatsKHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfaceFormatsKHR as *const ())),
    ("vkGetPhysicalDeviceSurfacePresentModesKHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfacePresentModesKHR as *const ())),
    ("vkGetPhysicalDeviceSurfaceSupportKHR", crate::Function(crate::present::vkGetPhysicalDeviceSurfaceSupportKHR as *const ())),
    ("vkGetPhysicalDeviceToolProperties", crate::Function(vkGetPhysicalDeviceToolProperties as *const ())),
    ("vkGetPhysicalDeviceToolPropertiesEXT", crate::Function(vkGetPhysicalDeviceToolProperties as *const ())),
    ("vkGetPhysicalDeviceWin32PresentationSupportKHR", crate::Function(crate::present::vkGetPhysicalDeviceWin32PresentationSupportKHR as *const ())),
    ("vkGetPipelineCacheData", crate::Function(vkGetPipelineCacheData as *const ())),
    ("vkGetPrivateData", crate::Function(crate::private::vkGetPrivateData as *const ())),
    ("vkGetPrivateDataEXT", crate::Function(crate::private::vkGetPrivateData as *const ())),
    ("vkGetQueryPoolResults", crate::Function(vkGetQueryPoolResults as *const ())),
    ("vkGetRayTracingCaptureReplayShaderGroupHandlesKHR", crate::Function(vkGetRayTracingCaptureReplayShaderGroupHandlesKHR as *const ())),
    ("vkGetRayTracingShaderGroupHandlesKHR", crate::Function(vkGetRayTracingShaderGroupHandlesKHR as *const ())),
    ("vkGetRayTracingShaderGroupHandlesNV", crate::Function(vkGetRayTracingShaderGroupHandlesKHR as *const ())),
    ("vkGetRayTracingShaderGroupStackSizeKHR", crate::Function(vkGetRayTracingShaderGroupStackSizeKHR as *const ())),
    ("vkGetRenderAreaGranularity", crate::Function(vkGetRenderAreaGranularity as *const ())),
    ("vkGetRenderingAreaGranularity", crate::Function(vkGetRenderingAreaGranularity as *const ())),
    ("vkGetRenderingAreaGranularityKHR", crate::Function(vkGetRenderingAreaGranularity as *const ())),
    ("vkGetSemaphoreCounterValue", crate::Function(vkGetSemaphoreCounterValue as *const ())),
    ("vkGetSemaphoreCounterValueKHR", crate::Function(vkGetSemaphoreCounterValue as *const ())),
    ("vkGetSwapchainImagesKHR", crate::Function(crate::present::vkGetSwapchainImagesKHR as *const ())),
    ("vkInvalidateMappedMemoryRanges", crate::Function(crate::memory::vkInvalidateMappedMemoryRanges as *const ())),
    ("vkMapMemory", crate::Function(crate::memory::vkMapMemory as *const ())),
    ("vkMapMemory2", crate::Function(crate::memory::vkMapMemory2 as *const ())),
    ("vkMapMemory2KHR", crate::Function(crate::memory::vkMapMemory2 as *const ())),
    ("vkMergePipelineCaches", crate::Function(vkMergePipelineCaches as *const ())),
    ("vkQueueBindSparse", crate::Function(vkQueueBindSparse as *const ())),
    ("vkQueuePresentKHR", crate::Function(crate::present::vkQueuePresentKHR as *const ())),
    ("vkQueueSubmit", crate::Function(vkQueueSubmit as *const ())),
    ("vkQueueSubmit2", crate::Function(vkQueueSubmit2 as *const ())),
    ("vkQueueSubmit2KHR", crate::Function(vkQueueSubmit2 as *const ())),
    ("vkQueueWaitIdle", crate::Function(crate::wait::vkQueueWaitIdle as *const ())),
    ("vkResetCommandBuffer", crate::Function(crate::record::vkResetCommandBuffer as *const ())),
    ("vkResetCommandPool", crate::Function(vkResetCommandPool as *const ())),
    ("vkResetDescriptorPool", crate::Function(vkResetDescriptorPool as *const ())),
    ("vkResetEvent", crate::Function(vkResetEvent as *const ())),
    ("vkResetFences", crate::Function(vkResetFences as *const ())),
    ("vkResetQueryPool", crate::Function(vkResetQueryPool as *const ())),
    ("vkResetQueryPoolEXT", crate::Function(vkResetQueryPool as *const ())),
    ("vkSetEvent", crate::Function(vkSetEvent as *const ())),
    ("vkSetPrivateData", crate::Function(crate::private::vkSetPrivateData as *const ())),
    ("vkSetPrivateDataEXT", crate::Function(crate::private::vkSetPrivateData as *const ())),
    ("vkSignalSemaphore", crate::Function(vkSignalSemaphore as *const ())),
    ("vkSignalSemaphoreKHR", crate::Function(vkSignalSemaphore as *const ())),
    ("vkTransitionImageLayout", crate::Function(vkTransitionImageLayout as *const ())),
    ("vkTransitionImageLayoutEXT", crate::Function(vkTransitionImageLayout as *const ())),
    ("vkTrimCommandPool", crate::Function(vkTrimCommandPool as *const ())),
    ("vkTrimCommandPoolKHR", crate::Function(vkTrimCommandPool as *const ())),
    ("vkUnmapMemory", crate::Function(crate::memory::vkUnmapMemory as *const ())),
    ("vkUnmapMemory2", crate::Function(crate::memory::vkUnmapMemory2 as *const ())),
    ("vkUnmapMemory2KHR", crate::Function(crate::memory::vkUnmapMemory2 as *const ())),
    ("vkUpdateDescriptorSetWithTemplate", crate::Function(crate::descriptors::vkUpdateDescriptorSetWithTemplate as *const ())),
    ("vkUpdateDescriptorSetWithTemplateKHR", crate::Function(crate::descriptors::vkUpdateDescriptorSetWithTemplate as *const ())),
    ("vkUpdateDescriptorSets", crate::Function(vkUpdateDescriptorSets as *const ())),
    ("vkWaitForFences", crate::Function(crate::wait::vkWaitForFences as *const ())),
    ("vkWaitSemaphores", crate::Function(crate::wait::vkWaitSemaphores as *const ())),
    ("vkWaitSemaphoresKHR", crate::Function(crate::wait::vkWaitSemaphores as *const ())),
    ("vkWriteAccelerationStructuresPropertiesKHR", crate::Function(vkWriteAccelerationStructuresPropertiesKHR as *const ())),
];
