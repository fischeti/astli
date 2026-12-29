// What a connection gives a port: an input the value of an expression,
// converted to the port's type, and an output the bits it is written to,
// through a net of its own where their widths differ. An array of instances
// shares a value or takes an element each, the last the lowest. An input
// left out has its default, or that of its type if it is a variable: 0 in the
// bits of two states, while a net floats.
module child #(parameter int W = 4) (
  input logic [W-1:0] a,
  input logic signed [7:0] b,
  input logic c = 1'b1,
  output logic [W-1:0] y,
  output logic signed [3:0] z
);
  assign y = c ? a : ~a;
  assign z = b[5:2];
endmodule

module elements (input logic [3:0] a[2], output logic [3:0] y[2]);
  assign y[0] = a[1], y[1] = a[0];
endmodule

module inverter (input logic [3:0] a, output logic [3:0] y);
  assign y = ~a;
endmodule

// A net declared again as the port it is, whose initialiser is an assignment.
module listed (a, y);
  input [3:0] a;
  output [3:0] y;
  wire [3:0] y = ~a;
endmodule

typedef struct { bit [1:0] two; logic [1:0] four; } mixed_t;

module open (
  input var bit [1:0] variable,
  input var bit [1:0] cells[2],
  input var mixed_t mixed,
  input var logic [1:0] four,
  input var bit [1:0] given = 2'b10,
  input logic [1:0] net,
  output logic [1:0] y[7]
);
  assign y = '{variable, cells[1], mixed.two, mixed.four, four, given, net};
endmodule

module top (
  input logic [7:0] a,
  input logic signed [3:0] s,
  input logic [3:0] e[2],
  input logic c,
  output logic [3:0] exact, narrow_part, split_high, split_low,
  output logic [7:0] extended, many,
  output logic [1:0] truncated,
  output logic [3:0] shared,
  output logic [3:0] swapped[2], each[2],
  output logic [7:0] implicit_y,
  output logic [3:0] listed_y,
  output logic [1:0] left_out[7], positions[7], written[2][7]
);
  logic [7:0] b;
  logic signed [3:0] z;
  logic [7:0] y;
  assign b = a ^ 8'h0f;
  assign implicit_y = y;
  child u_convert (.a(a + 8'd1), .b(s), .c, .y(exact), .z(extended));
  child u_default (.a(a[5:2]), .b(a), .y({narrow_part[3:2], narrow_part[1:0]}), .z(truncated));
  child #(.W(8)) u_split (.a, .b('0), .c(1'b0), .y({split_high, split_low}), .z());
  child u_array[1:0] (.a, .b(8'(s)), .c, .y(many), .z({shared, z}));
  child #(.W(8)) u_star (.z(), .*);
  inverter u_each[4:3] (.a(e), .y(each));
  elements u_elements (.a(e), .y(swapped));
  listed u_listed (.a(a[3:0]), .y(listed_y));
  open u_left_out (.y(left_out));
  open u_position (, , , , , , positions);
  open u_written[2] (
    .variable(), .cells(), .mixed(), .four(), .net(), .y(written)
  );
endmodule
