// What a module holds, and what it does not: bits that no hardware reads.
module top (input logic clk, rst_n, we, input logic [1:0] at, input logic [7:0] d);
  plain u_plain (.*, .q(), .low());
  memory u_memory (.*, .row(), .all());
  next_state u_next_state (.*, .row());
  constant_index u_constant_index (.*, .q());
  row_of_next u_row_of_next (.*, .q());
  bits u_bits (.*, .q());
  latches u_latches (.*, .q());
  unread u_unread (.*);
  asserted u_asserted (.*, .q());
  chain u_chain (.*, .q());
  into_instance u_into_instance (.*);
  into_opaque u_into_opaque (.*);
  cleared u_cleared (.*, .clear(rst_n), .row());
endmodule

// 8 and 4 flip-flops, two registers of one process.
module plain (input logic clk, rst_n, input logic [7:0] d, output logic [7:0] q,
              output logic [3:0] low);
  always_ff @(posedge clk or negedge rst_n) begin
    if (!rst_n) begin
      q <= '0;
      low <= '0;
    end else begin
      q <= d;
      low <= d[3:0];
    end
  end
endmodule

// 32 in an array, written in the process.
module memory (input logic clk, we, input logic [1:0] at, input logic [7:0] d,
               output logic [7:0] row, output logic [7:0] all [4]);
  logic [7:0] mem [4];
  always_ff @(posedge clk) if (we) mem[at] <= d;
  assign row = mem[at];
  assign all = mem;
endmodule

// 32 in an array, whose next value the logic before the register gives.
module next_state (input logic clk, rst_n, we, input logic [1:0] at, input logic [7:0] d,
                   output logic [7:0] row);
  logic [3:0][7:0] mem_d, mem_q;
  always_comb begin
    mem_d = mem_q;
    if (we) mem_d[at] = d;
  end
  always_ff @(posedge clk or negedge rst_n)
    if (!rst_n) mem_q <= '0;
    else mem_q <= mem_d;
  assign row = mem_q[at];
endmodule

// 32, a shift register: it takes no index to write.
module constant_index (input logic clk, input logic [7:0] d, output logic [7:0] q);
  logic [7:0] stages [4];
  always_ff @(posedge clk) begin
    stages[0] <= d;
    for (int i = 1; i < 4; i++) stages[i] <= stages[i-1];
  end
  assign q = stages[3];
endmodule

// 8: a row of the next value of an array that is not itself held.
module row_of_next (input logic clk, input logic [1:0] at, input logic [7:0] d,
                    output logic [7:0] q);
  logic [3:0][7:0] rows;
  always_comb begin
    rows = '0;
    rows[at] = d;
  end
  always_ff @(posedge clk) q <= rows[2];
endmodule

// 4: a bit of a vector is no row.
module bits (input logic clk, we, input logic [1:0] at, output logic [3:0] q);
  always_ff @(posedge clk) q[at] <= we;
endmodule

// 8 latch bits. The temporary, which holds its value too, is not read.
module latches (input logic we, input logic [7:0] d, output logic [7:0] q);
  logic [7:0] temporary;
  always_latch if (we) q = d;
  always_comb if (we) temporary = d;
endmodule

// None.
module unread (input logic clk, input logic [7:0] d);
  logic [7:0] q;
  always_ff @(posedge clk) q <= d;
endmodule

// 8: what an assertion and a display read is not hardware.
module asserted (input logic clk, input logic [7:0] d, output logic [7:0] q);
  logic [7:0] copy;
  always_ff @(posedge clk) begin
    q <= d;
    copy <= d;
  end
  always_ff @(posedge clk) $display("%h", copy);
  assert property (@(posedge clk) copy == q);
endmodule

// 16: what gives the next value of a register that is read is read.
// Two that read each other alone are not.
module chain (input logic clk, input logic [7:0] d, output logic [7:0] q);
  logic [7:0] first, between, ping, pong;
  always_ff @(posedge clk) first <= d;
  assign between = ~first;
  always_ff @(posedge clk) q <= between;
  always_ff @(posedge clk) ping <= pong + d;
  always_ff @(posedge clk) pong <= ping;
endmodule

// 8, read by the instance.
module into_instance (input logic clk, input logic [7:0] d);
  logic [7:0] q;
  always_ff @(posedge clk) q <= d;
  unread u_unread (.clk, .d(q));
endmodule

// 8: a construct that is not lowered may do anything with it.
module into_opaque (input logic clk, input logic [7:0] d);
  logic [7:0] q;
  wire [7:0] pad;
  always_ff @(posedge clk) q <= d;
  assign pad = q[0] ? q : 'z;
endmodule

// 36 in an array, in two registers for each row: the clear reaches one bit.
module cleared (input logic clk, we, clear, input logic [1:0] at, input logic [7:0] d,
                output logic [8:0] row);
  typedef struct packed {logic valid; logic [7:0] data;} row_t;
  row_t [3:0] mem_d, mem_q;
  always_comb begin
    mem_d = mem_q;
    if (we) mem_d[at] = {1'b1, d};
  end
  always_ff @(posedge clk)
    if (clear) for (int i = 0; i < 4; i++) mem_q[i].valid <= 1'b0;
    else mem_q <= mem_d;
  assign row = mem_q[at];
endmodule
