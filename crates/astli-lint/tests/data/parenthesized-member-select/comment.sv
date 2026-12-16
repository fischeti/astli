// A comment among the parentheses the fix would delete is kept, so the
// finding has no fix.
module comment (
  output logic [3:0] f_o
);
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;

  s_t s;

  assign f_o = (s  /* the whole struct */).f;
endmodule
