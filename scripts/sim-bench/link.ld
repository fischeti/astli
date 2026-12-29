SECTIONS {
  . = DEFINED(origin) ? origin : 0;
  .text : { *(.text.init) *(.text*) }
  .rodata : { *(.rodata*) *(.srodata*) }
  . = ALIGN(16);
  .data : { *(.data*) *(.sdata*) }
  . = ALIGN(16);
  __bss_start = .;
  .bss : { *(.bss*) *(.sbss*) *(COMMON) }
  . = ALIGN(16);
  _end = .;
  _stack = . + 0x4000;
}
