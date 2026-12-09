import 'package:flutter/material.dart';

import '../api_client.dart';

class DashboardPage extends StatefulWidget {
  final Future<List<WorkflowSummary>> Function()? loadWorkflows;

  const DashboardPage({super.key, this.loadWorkflows});

  @override
  State<DashboardPage> createState() => _DashboardPageState();
}

class _DashboardPageState extends State<DashboardPage> {
  List<WorkflowSummary> _workflows = [];
  bool _isLoading = true;
  String? _errorMessage;

  @override
  void initState() {
    super.initState();
    _loadWorkflows();
  }

  Future<void> _loadWorkflows() async {
    try {
      final load = widget.loadWorkflows ?? ApiClient.instance.listWorkflows;
      final workflows = await load();
      if (!mounted) return;
      setState(() {
        _workflows = workflows;
        _errorMessage = null;
        _isLoading = false;
      });
    } catch (error) {
      debugPrint('Could not load workflows: $error');
      if (!mounted) return;
      setState(() {
        _errorMessage = error.toString();
        _isLoading = false;
      });
    }
  }

  Future<void> _retryLoading() async {
    setState(() {
      _isLoading = true;
      _errorMessage = null;
    });
    await _loadWorkflows();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Workflows')),
      body: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 720),
          child: _buildContent(),
        ),
      ),
    );
  }

  Widget _buildContent() {
    if (_isLoading) {
      return const Center(child: CircularProgressIndicator());
    }
    if (_errorMessage != null) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(_errorMessage!, textAlign: TextAlign.center),
              const SizedBox(height: 12),
              TextButton(
                onPressed: _retryLoading,
                child: const Text('Try again'),
              ),
            ],
          ),
        ),
      );
    }
    if (_workflows.isEmpty) {
      return const Center(child: Text('No workflows yet.'));
    }

    return ListView.separated(
      padding: const EdgeInsets.all(16),
      itemCount: _workflows.length,
      separatorBuilder: (_context, _index) => const SizedBox(height: 8),
      itemBuilder: (context, index) {
        final workflow = _workflows[index];
        return Card(
          child: ListTile(
            title: Text(workflow.name),
            subtitle: Text('Version ${workflow.version}'),
            trailing: Chip(
              label: Text(workflow.enabled ? 'Active' : 'Disabled'),
            ),
          ),
        );
      },
    );
  }
}
