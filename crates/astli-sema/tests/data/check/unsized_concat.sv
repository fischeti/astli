// An unsized literal among the operands of a packed concatenation or
// replication: a decimal, a based literal without a width, a fill. A
// replication's count, a sized literal, a parameter and an unpacked array's
// concatenation, whose elements need no width, are not reported, nor is one
// that may be unpacked: compared with `==`, or given to what a type
// parameter names.
module t #(parameter P = 1, parameter type T = logic [7:0]) (
  input logic [3:0] a,
  output logic [35:0] y,
  output logic [35:0] z
);
  localparam logic [7:0] C = {4'd0, 'hf};
  localparam int Q [2] = {1, 2};
  logic [35:0] w = {32'd0, '1};
  int q [$];
  int arr [2];
  T tp;
  logic b;
  assign y = {a, 1};
  assign z = {2{1}};
  assign b = ^{a, '0} | ({a, 2} == 6'd0);
  always_comb begin
    w = b ? {a, 32'd1} : {a, 'd1};
    w = {4{a}} | {a, P} | {a, 4'b1};
    q = {1, 2, 3};
    arr = {1, 2};
    tp = {4'd0, 4};
  end
endmodule
