/* Cada grupo de permissões começa em página própria, para que o carregador
   possa mapear código sem escrita e dados sem execução. */
OUTPUT_FORMAT(elf64-x86-64)
ENTRY(kernel_entry)

PHDRS
{
    rodata PT_LOAD FLAGS(4);
    text   PT_LOAD FLAGS(5);
    data   PT_LOAD FLAGS(6);
}

SECTIONS
{
    . = 0xffffffff80000000; /* igual a base::layout::KERNEL */
    __kernel_start = .;
    .rodata : ALIGN(4K) { *(.rodata .rodata.*) } :rodata
    .eh_frame_hdr : { *(.eh_frame_hdr) } :rodata
    .eh_frame : { *(.eh_frame .eh_frame.*) } :rodata
    .text : ALIGN(4K) { *(.text .text.*) } :text
    .data : ALIGN(4K) { *(.data .data.*) *(.got .got.*) } :data
    .bss : { *(.bss .bss.*) *(COMMON) } :data
    . = ALIGN(4K);
    __kernel_end = .;
    /DISCARD/ : { *(.comment) *(.note*) }
}
