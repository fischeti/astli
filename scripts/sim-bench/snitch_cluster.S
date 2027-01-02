# Each core of a cluster multiplies and adds numbers of the memory they share,
# and the first then writes its result outside.
    .globl _start
_start:
    csrw mie, zero
    li   t0, 0x2000                # the floating-point unit is on
    csrs mstatus, t0
    lui  t0, 0x80000               # from where instructions are cached
    la   t1, run
    add  t1, t1, t0
    jr   t1
    .align 6
run:
    csrr a0, mhartid
    li   a1, 0x18000000            # the shared memory
    slli a3, a0, 2
    add  a3, a3, a1
    sw   zero, 0(a3)               # not done
    li   t0, 0x1000                # 4 KiB for each core
    mul  t1, a0, t0
    add  a2, a1, t1
    addi a2, a2, 0x100
    addi t2, a0, 3
    fcvt.d.w fa0, t2
    fcvt.d.w fa1, zero
    li   t3, 128
    mv   t4, a2
1:  fcvt.d.w fa2, t3
    fsd  fa2, 0(t4)
    addi t4, t4, 8
    addi t3, t3, -1
    bnez t3, 1b
    li   s0, 100                   # how often all of it
2:  li   t3, 126
    mv   t4, a2
3:  fld  fa2, 0(t4)
    fld  fa3, 8(t4)
    fmadd.d fa1, fa2, fa0, fa3
    lw   t5, 0(t4)
    add  s1, s1, t5
    xor  s2, s2, s1
    mul  s3, s1, s2
    fsd  fa1, 16(t4)
    addi t4, t4, 8
    addi t3, t3, -1
    bnez t3, 3b
    fcvt.d.w fa1, t2
    addi s0, s0, -1
    bnez s0, 2b
    add  s1, s1, s3
    li   t0, 1
    sw   t0, 0(a3)
    bnez a0, 5f
    addi a4, a1, 36
4:  lw   t1, 0(a1)                 # the first waits for the others
    beqz t1, 4b
    addi a1, a1, 4
    bne  a1, a4, 4b
    fence
    li   t0, 0x20000000
    sw   s1, 0(t0)
    sw   s1, 4(t0)
5:  wfi
    j    5b
