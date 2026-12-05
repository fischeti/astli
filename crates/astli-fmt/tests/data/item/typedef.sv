// An `enum`, `struct` or `union` has one entry per line: members line up as
// declarations do, and variants on their `=`. The name follows the `}`. A
// class's may be `local` or `protected`. One through an element of an
// interface port array has no space before the select.
package p;
  typedef logic   [7:0]   byte_t;
  typedef enum logic [7:0] {OP_JALR = 8'hA0, OP_ADDI = 8'h47,
    OP_LDW = 8'h0B} opcode_e;
  typedef enum logic [1:0] {  // A 2-bit enumerated type
    AccWrite,
    AccRead,  // reads
`ifdef PAUSE
    AccPause
`endif
  } access_e;
  typedef struct packed {
    logic [2:0] field;
    opcode_e op;
    struct packed { logic a; } inner;
  } baz_t;
  typedef union packed { logic [7:0] raw; byte_t b; } u_t;
endpackage
class c;
  local   typedef logic [3:0] t;
  protected typedef struct packed { logic a; } s_t;
endclass
module m (bus_if bus [2]);
  typedef bus [0] . id_t t;
endmodule
