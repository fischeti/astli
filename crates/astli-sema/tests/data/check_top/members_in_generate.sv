// A struct's member in a generate block is judged where the block is
// built, and not told where it never is.
module top;
  typedef struct packed { logic req; } ctrl_t;
  ctrl_t c;
  logic x, y;
  if (0) begin : gen_never
    assign x = c.wr_data;
  end
  if (1) begin : gen_built
    assign y = c.wr_ack;
  end
endmodule
