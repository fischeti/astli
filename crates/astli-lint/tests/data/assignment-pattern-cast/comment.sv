// A comment among the parentheses the fix would delete is kept, so the
// finding has no fix.
module comment (
  output logic [7:0] s_o
);
  typedef struct packed {
    logic [3:0] f;
    logic [3:0] h;
  } s_t;

  assign s_o = s_t'(  // the fields
    '{f: 4'h1, h: 4'h2});
endmodule
