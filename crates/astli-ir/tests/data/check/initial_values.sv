// Hardware that reads what only an initial value sets, which synthesis
// ignores.
interface bus;
  logic [3:0] tie = 4'h7;
  logic valid;
endinterface

module leaf (
  input logic [3:0] d,
  input logic en = 1'b1,
  input var bit [3:0] open,
  output logic [3:0] q,
  // Read by what instantiates the module.
  output logic ready = 1'b1
);
  assign q = en ? d : open;
endmodule

module top (
  input logic clk, a, b,
  input logic [1:0] n,
  output logic [3:0] x [7],
  output logic y, z
);
  typedef struct { logic [3:0] a = 4'h5; logic [3:0] b; } pair_t;

  logic [3:0] rom [4] = '{1, 2, 3, 4};
  // Declared as a wire would be, but it holds `a & b` of time zero.
  logic both = a & b;
  logic [3:0] part = 4'hA;
  pair_t pair;
  logic [3:0] fed = 4'h3;
  bus i_bus ();

  always_ff @(posedge clk) part[0] <= a;
  assign pair.b = {4{b}};
  assign x[0] = rom[n];
  assign y = both;
  assign x[1] = {3'b0, part[2]};
  assign x[2] = pair.a;
  leaf i_leaf (.d(fed), .open(), .q(x[3]), .ready(z));
  assign x[4] = i_bus.tie;

  // Nothing else may set a constant.
  const logic [3:0] table_c [4] = '{4, 3, 2, 1};
  localparam logic [3:0] Table [4] = '{4, 3, 2, 1};
  assign x[5] = table_c[n] ^ Table[n];

  // Something sets every bit of these that is read, or nothing reads them.
  logic [3:0] count = '0;
  logic [3:0] half = 4'hC;
  logic [1:0] pipe = '0;
  logic unused = ^n;
  logic [3:0] filled [4] = '{default: 0};
  initial $readmemh("filled.hex", filled);
  always_ff @(posedge clk) begin
    count <= count + 1;
    half[1:0] <= n;
    pipe[0] <= a;
  end
  always_ff @(posedge clk) pipe[1] <= pipe[0];
  assign x[6] = count ^ {2'b0, pipe} ^ {2'b0, half[1:0]} ^ filled[n];
  initial $display("%b", unused);
endmodule
