// The signals of an interface and of a generate block are told by where they
// are declared, and a function's reads are its process's, though no list
// writes them out. A process in a loop is reported once.
interface bus_if;
  logic valid;
  logic data;
  modport sink(input valid, input data);
endinterface

module scopes (
  bus_if.sink        bus,
  input  logic [3:0] a_i,
  input  logic       b_i,
  output logic [4:0] y_o,
  output logic [3:0] lane_o,
  output logic [1:0] ok_o
);
  // Lacks `bus.data`.
  always @(bus.valid) y_o[0] = bus.valid & bus.data;
  always @(bus.valid or bus.data) ok_o[0] = bus.valid & bus.data;

  // An interface of its own.
  bus_if inner[2] ();
  assign inner[0].valid = a_i[0];
  assign inner[0].data = b_i;
  assign inner[1].valid = a_i[1];
  assign inner[1].data = b_i;
  always @(inner[1].valid or inner[1].data) ok_o[1] = inner[1].valid & inner[1].data;

  // Lacks what the function reads.
  function automatic logic masked(logic value);
    return value & b_i;
  endfunction
  always @(a_i) y_o[1] = masked(a_i[0]);

  // Lacks `held`, of each lane.
  for (genvar i = 0; i < 4; i++) begin : gen_lane
    logic held;
    assign held = a_i[i] ^ b_i;
    always @(a_i[i]) lane_o[i] = a_i[i] & held;
  end

  // A signal of a generate block, named from outside it: the second lacks it.
  if (1) begin : gen_arm
    logic picked;
    assign picked = b_i;
  end
  always @(gen_arm.picked) y_o[2] = gen_arm.picked;
  always @(a_i) y_o[3] = a_i[0] & gen_arm.picked;
  always @(b_i) y_o[4] = b_i;
endmodule
